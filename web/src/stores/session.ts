import { defineStore } from "pinia";
import { computed, shallowRef } from "vue";
import { ApiError, request, type RequestOptions } from "@/api/http";
import type { SessionResponse, Tokens, User } from "@/api/models";
import { i18n } from "@/i18n";

const storageKey = "dawnplane-session";

function isUnauthorized(error: unknown): error is ApiError {
    return error instanceof ApiError && error.status === 401;
}

function signInError() {
    return new ApiError(401, i18n.global.t("errors.signIn"));
}

function readStoredAccessToken(): string | undefined {
    try {
        const raw = sessionStorage.getItem(storageKey);
        if (!raw) {
            return undefined;
        }
        const stored = JSON.parse(raw) as { access_token?: unknown } | null;
        if (typeof stored?.access_token === "string") {
            return stored.access_token;
        }
    } catch {}
    return undefined;
}

export const useSession = defineStore("session", () => {
    const user = shallowRef<User>();
    const accessToken = shallowRef(readStoredAccessToken());
    const signedIn = computed(() => Boolean(accessToken.value));
    let refreshInFlight: Promise<string> | undefined;
    let restoreInFlight: Promise<void> | undefined;
    let signingOut = false;
    let sessionVersion = 0;

    function setAccessToken(token?: string) {
        accessToken.value = token;
        if (!token) {
            user.value = undefined;
            sessionVersion++;
        }
        try {
            if (token) {
                sessionStorage.setItem(
                    storageKey,
                    JSON.stringify({ access_token: token }),
                );
            } else {
                sessionStorage.removeItem(storageKey);
            }
        } catch {}
    }

    function refresh(): Promise<string> {
        if (refreshInFlight) {
            return refreshInFlight;
        }
        if (signingOut) {
            return Promise.reject(signInError());
        }
        const version = sessionVersion;
        let pending: Promise<string> | undefined;
        pending = request<Tokens>("/authentication/refresh?web=true", {
            method: "POST",
            body: {},
        })
            .then((tokens) => {
                if (
                    typeof tokens?.access_token !== "string" ||
                    !tokens.access_token
                ) {
                    throw new SyntaxError("missing access token");
                }
                if (version !== sessionVersion) {
                    throw new ApiError(
                        401,
                        i18n.global.t("errors.sessionChanged"),
                    );
                }
                setAccessToken(tokens.access_token);
                return tokens.access_token;
            })
            .catch((error: unknown) => {
                if (isUnauthorized(error) && version === sessionVersion) {
                    setAccessToken();
                }
                throw error;
            })
            .finally(() => {
                if (refreshInFlight === pending) {
                    refreshInFlight = undefined;
                }
            });
        refreshInFlight = pending;
        return pending;
    }

    async function api<T>(path: string, options?: RequestOptions): Promise<T> {
        options?.signal?.throwIfAborted();
        if (signingOut) {
            throw signInError();
        }
        const version = sessionVersion;
        function checkSession() {
            options?.signal?.throwIfAborted();
            if (version !== sessionVersion) {
                throw new ApiError(401, i18n.global.t("errors.sessionChanged"));
            }
            if (signingOut) {
                throw signInError();
            }
        }
        async function requestCurrent(token: string): Promise<T> {
            checkSession();
            const data = await request<T>(path, options, token);
            checkSession();
            return data;
        }
        const token = accessToken.value ?? (await refresh());
        try {
            return await requestCurrent(token);
        } catch (error) {
            if (!isUnauthorized(error)) {
                throw error;
            }
            options?.signal?.throwIfAborted();
            if (version !== sessionVersion || signingOut) {
                throw error;
            }
            const currentToken =
                accessToken.value && accessToken.value !== token
                    ? accessToken.value
                    : await refresh();
            try {
                return await requestCurrent(currentToken);
            } catch (retryError) {
                if (
                    isUnauthorized(retryError) &&
                    version === sessionVersion &&
                    !signingOut &&
                    accessToken.value === currentToken
                ) {
                    setAccessToken();
                }
                throw retryError;
            }
        }
    }

    async function authenticate(
        mode: "login" | "signup",
        body: { email: string; password: string; name?: string },
    ) {
        const session = await request<SessionResponse>(
            `/authentication/${mode}?web=true`,
            {
                method: "POST",
                body,
            },
        );
        if (
            typeof session?.access_token !== "string" ||
            !session.access_token ||
            !session.user ||
            typeof session.user.id !== "string"
        ) {
            throw new SyntaxError("missing session");
        }
        sessionVersion++;
        refreshInFlight = undefined;
        restoreInFlight = undefined;
        setAccessToken(session.access_token);
        user.value = session.user;
    }

    async function restore(): Promise<void> {
        if (restoreInFlight) {
            return restoreInFlight;
        }
        if (signingOut) {
            return;
        }
        if (accessToken.value && user.value) {
            return;
        }
        const version = sessionVersion;
        let pending: Promise<void> | undefined;
        pending = (async () => {
            if (!accessToken.value) {
                try {
                    await refresh();
                } catch (error) {
                    if (isUnauthorized(error)) {
                        return;
                    }
                    throw error;
                }
            }
            if (
                version !== sessionVersion ||
                !accessToken.value ||
                user.value
            ) {
                return;
            }
            const restored = await api<User>("/authentication/me");
            if (
                typeof restored?.id !== "string" ||
                typeof restored.email !== "string"
            ) {
                throw new SyntaxError("missing user");
            }
            if (version === sessionVersion) {
                user.value = restored;
            }
        })().finally(() => {
            if (restoreInFlight === pending) {
                restoreInFlight = undefined;
            }
        });
        restoreInFlight = pending;
        return pending;
    }

    async function logout() {
        signingOut = true;
        try {
            await refreshInFlight?.catch(() => undefined);
            await request<void>("/authentication/logout?web=true", {
                method: "POST",
                body: {},
            });
            setAccessToken();
        } finally {
            signingOut = false;
        }
    }

    return { user, signedIn, api, authenticate, restore, logout };
});
