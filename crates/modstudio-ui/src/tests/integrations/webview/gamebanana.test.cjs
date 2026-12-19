const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const { join } = require("node:path");
const { test } = require("node:test");
const { runInNewContext } = require("node:vm");

const script = readFileSync(join(__dirname, "../../../integrations/webview/gamebanana.js"), "utf8");
const user = { _bIsLoggedIn: true, _idMemberRow: 12 };
const before = { _bAccessorHasLiked: false, _nLikeCount: 47 };
const after = { _bAccessorHasLiked: true, _nLikeCount: 48 };

async function vote(liked, responses, submit = true) {
    const writes = [];
    const replies = [];
    const window = { ipc: { postMessage: message => replies.push(JSON.parse(message)) } };
    window.top = window;
    const location = { origin: "https://gamebanana.com", pathname: "/apiv13/Member/UiConfig" };
    const fetch = async (path, options) => {
        if (options.method !== "GET") writes.push([options.method, path]);
        const body = responses.shift();
        if (body instanceof SyntaxError) return { ok: true, json: async () => { throw body; } };
        if (body instanceof Error) throw body;
        if (typeof body === "number") return { ok: false, status: body };
        return { ok: true, json: async () => body };
    };
    const run = runInNewContext("(" + script + ")", { window, location, fetch, AbortSignal });
    await run({ request: 1, member: 12, mod: 759277, liked });
    assert.equal(responses.length, 0);
    assert.equal(replies.length, 1);
    assert.deepEqual(writes, submit ? [[liked ? "POST" : "DELETE", "/apiv13/Mod/759277/Like"]] : []);
    return replies[0];
}

test("已达到目标状态时只同步，不重复提交", async () => {
    for (const state of [after, before]) {
        const liked = state._bAccessorHasLiked;
        assert.deepEqual(await vote(liked, [user, state], false), {
            request: 1, status: "liked", liked, count: state._nLikeCount
        });
    }
});

test("点赞与取消点赞都以服务端确认的计数为准", async () => {
    assert.equal((await vote(true, [user, before, after])).count, 48);
    assert.equal((await vote(false, [user, after, before])).count, 47);
});

test("写请求响应异常时回读账号和模组，不能重发点赞", async () => {
    for (const response of [new TypeError("断连"), new SyntaxError("空响应"), 500, {}, before, { _sErrorCode: "ERROR" }]) {
        const result = await vote(true, [user, before, response, user, after]);
        assert.deepEqual(result, { request: 1, status: "liked", liked: true, count: 48 });
    }
    const result = await vote(false, [user, after, 502, user, before]);
    assert.deepEqual(result, { request: 1, status: "liked", liked: false, count: 47 });
});

test("服务端未保存、拒绝或账号已变化时不确认成功", async () => {
    assert.equal((await vote(true, [{ _bIsLoggedIn: false }], false)).status, "guest");
    assert.equal((await vote(true, [{ ...user, _idMemberRow: 13 }], false)).status, "changed");
    assert.equal((await vote(true, [user, before, {}, user, before])).status, "unchanged");
    assert.equal((await vote(true, [user, before, { _sErrorCode: "ERROR" }, user, before])).status, "denied");
    assert.equal((await vote(true, [user, before, 429])).status, "rate_limited");
    assert.equal((await vote(true, [user, before, 401])).status, "guest");
    assert.equal((await vote(true, [user, before, 500, { ...user, _idMemberRow: 13 }])).status, "changed");
    assert.equal((await vote(false, [user, after, {}, user, { _bAccessorHasLiked: null }])).status, "failed");
});
