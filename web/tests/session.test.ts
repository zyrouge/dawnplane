import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { ApiError, request } from "@/api/http";
import { useSession } from "@/stores/session";

const fetchMock = vi.fn<typeof fetch>();

beforeEach(() => {
    const storage = new Map<string, string>();
    fetchMock.mockReset();
    fetchMock.mockImplementation(async () => {
        throw new Error("Unexpected fetch");
    });
    vi.stubGlobal("fetch", fetchMock);
    vi.stubGlobal("sessionStorage", {
        getItem: (key: string) => storage.get(key) ?? null,
        setItem: (key: string, value: string) => storage.set(key, value),
        removeItem: (key: string) => storage.delete(key),
    });
    setActivePinia(createPinia());
});

afterEach(() => {
    vi.unstubAllGlobals();
    setActivePinia(undefined);
});

function result(data: unknown) {
    return Response.json({ data });
}

function token(value: string) {
    return { access_token: value, token_type: "Bearer", expires_in: 60 };
}

function user(id: string) {
    return {
        id,
        actor_id: id,
        name: id,
        email: `${id}@example.com`,
    };
}

function deferredResponse() {
    let resolve!: (response: Response) => void;
    const promise = new Promise<Response>((done) => (resolve = done));
    return { promise, resolve };
}

async function authenticate(
    session: ReturnType<typeof useSession>,
    id: string,
) {
    fetchMock.mockImplementation(async () =>
        result({ ...token(id), user: user(id) }),
    );
    await session.authenticate("login", {
        email: `${id}@example.com`,
        password: "test-password",
    });
}

test("an already aborted request does not refresh or dispatch", async () => {
    const session = useSession();
    await expect(
        session.api("/resource", { signal: AbortSignal.abort() }),
    ).rejects.toMatchObject({ name: "AbortError" });
    expect(fetchMock).not.toHaveBeenCalled();
});

test("aborting during refresh prevents dispatch after refresh", async () => {
    const session = useSession();
    const refresh = deferredResponse();
    const controller = new AbortController();
    fetchMock.mockImplementation(async (url) => {
        expect(url).toBe("/api/authentication/refresh?web=true");
        return refresh.promise;
    });
    const pending = session.api("/resource", { signal: controller.signal });
    controller.abort();
    refresh.resolve(result(token("refreshed")));
    await expect(pending).rejects.toMatchObject({ name: "AbortError" });
    expect(fetchMock).toHaveBeenCalledTimes(1);
});

test("an old session's response is rejected after signing in as another user", async () => {
    const session = useSession();
    await authenticate(session, "alice");
    const old = deferredResponse();
    fetchMock.mockImplementation(async () => old.promise);
    const pending = session.api("/resource");
    await authenticate(session, "bob");
    old.resolve(result({ old: true }));
    await expect(pending).rejects.toBeInstanceOf(ApiError);
    await expect(pending).rejects.toMatchObject({ status: 401 });
    expect(session.user?.id).toBe("bob");
});

test("parallel unauthorized requests share one refresh", async () => {
    const session = useSession();
    await authenticate(session, "alice");
    let refreshes = 0;
    fetchMock.mockImplementation(async (url, init) => {
        if (url === "/api/authentication/refresh?web=true") {
            refreshes++;
            return result(token("new"));
        }
        if (new Headers(init?.headers).get("authorization") === "Bearer new") {
            return result("retried");
        }
        return new Response(null, { status: 401 });
    });
    await expect(
        Promise.all([session.api("/a"), session.api("/b")]),
    ).resolves.toEqual(["retried", "retried"]);
    expect(refreshes).toBe(1);
});

test("request errors keep client details but discard server error bodies", async () => {
    fetchMock.mockImplementation(async () =>
        Response.json(
            { errors: [{ message: "  expected error  " }] },
            { status: 403 },
        ),
    );
    await expect(request("/failure")).rejects.toMatchObject({
        message: "expected error",
        status: 403,
    });
    fetchMock.mockImplementation(
        async () => new Response("  expected text error  ", { status: 400 }),
    );
    await expect(request("/failure")).rejects.toMatchObject({
        message: "expected text error",
        status: 400,
    });
    let canceled = false;
    fetchMock.mockImplementation(
        async () =>
            new Response(
                new ReadableStream({
                    cancel() {
                        canceled = true;
                    },
                }),
                { status: 503 },
            ),
    );
    await expect(request("/failure")).rejects.toMatchObject({ status: 503 });
    expect(canceled).toBe(true);
});
