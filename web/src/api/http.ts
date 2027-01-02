import { i18n } from "@/i18n";

export class ApiError extends Error {
    readonly status: number;

    constructor(status: number, message: string) {
        super(message);
        this.status = status;
    }
}

export interface RequestOptions {
    method?: "GET" | "POST" | "PATCH" | "DELETE";
    body?: unknown;
    signal?: AbortSignal;
}

interface ApiErrorItem {
    code?: unknown;
    message?: unknown;
}

interface ApiErrorEnvelope {
    errors?: ApiErrorItem[];
}

interface ApiSuccessEnvelope<T> {
    data: T;
}

export async function request<T>(
    path: string,
    options: RequestOptions = {},
    token?: string,
): Promise<T> {
    const headers = new Headers({ Accept: "application/json" });
    if (token) {
        headers.set("Authorization", `Bearer ${token}`);
    }
    if (options.body !== undefined) {
        headers.set("Content-Type", "application/json");
    }
    const response = await fetch(`/api${path}`, {
        method: options.method,
        body: JSON.stringify(options.body),
        signal: options.signal,
        headers,
        credentials: "same-origin",
        cache: "no-store",
    });
    if (!response.ok) {
        let message: string | undefined;
        if (response.status >= 500) {
            void response.body?.cancel().catch(() => undefined);
        } else if (
            response.headers.get("Content-Type")?.includes("application/json")
        ) {
            const envelope = (await response
                .json()
                .catch(() => null)) as ApiErrorEnvelope | null;
            const item = envelope?.errors?.[0];
            message = [item?.message, item?.code].find(
                (value): value is string =>
                    typeof value === "string" && value.trim().length > 0,
            );
        } else {
            message =
                (await response.text().catch(() => "")).trim() || undefined;
        }
        const fallbackKey = (
            {
                403: "errors.forbidden",
                404: "errors.notFound",
                429: "errors.tooManyRequests",
                503: "errors.unavailable",
            } as Record<number, string>
        )[response.status];
        const fallback = fallbackKey
            ? i18n.global.t(fallbackKey)
            : i18n.global.t("errors.requestFailed", {
                  status: response.status,
              });
        throw new ApiError(response.status, message?.trim() || fallback);
    }
    if (response.status === 204) {
        return undefined as T;
    }
    const envelope = (await response.json()) as
        ApiSuccessEnvelope<T> | { success: false };
    if ("data" in envelope) {
        return envelope.data;
    }
    throw new SyntaxError("missing response data");
}

export function errorMessage(error: unknown): string {
    if (error instanceof ApiError) {
        return error.message;
    }
    if (error instanceof SyntaxError) {
        return i18n.global.t("errors.unexpectedResponse");
    }
    return i18n.global.t("errors.network");
}
