async ({ request, member, mod, liked }) => {
    if (window !== window.top || location.origin !== "https://gamebanana.com"
        || location.pathname !== "/apiv13/Member/UiConfig") return;
    const reply = result => window.ipc.postMessage(JSON.stringify({ request, ...result }));
    const api = async (path, method = "GET") => {
        const response = await fetch("/apiv13/" + path, {
            method, credentials: "same-origin", redirect: "error", cache: "no-store",
            signal: method === "GET" ? undefined : AbortSignal.timeout(10000),
            headers: { Accept: "application/json" }
        });
        if (!response.ok) throw new Error(String(response.status));
        const body = await response.json();
        if (body._sErrorCode || body._aError || body._aErrors?.length || body._sError || body._bSuccess === false)
            throw new Error("rejected");
        return body;
    };
    const currentMember = async () => {
        const user = await api("Member/UiConfig?_sUrl=%2F");
        if (user._bIsLoggedIn === false) throw new Error("401");
        const id = Number(user._idMemberRow);
        if (!user._bIsLoggedIn || !Number.isSafeInteger(id) || id < 1) throw new Error("identity");
        if (mod && member !== id) throw new Error("changed");
        return id;
    };
    try {
        const id = await currentMember();
        if (!mod) {
            const profile = await api("Member/" + id + "?_csvProperties=_sName");
            return reply({ status: "member", id, name: profile._sName });
        }
        const path = "Mod/" + mod;
        const readLike = () => api(path + "?_csvProperties=_bAccessorHasLiked,_nLikeCount&_=" + Date.now());
        const confirmed = state => state?._bAccessorHasLiked === liked
            && Number.isSafeInteger(state._nLikeCount) && state._nLikeCount >= 0;
        let state = await readLike();
        let failure;
        if (state._bAccessorHasLiked === !liked) {
            try {
                state = await api(path + "/Like", liked ? "POST" : "DELETE");
            } catch (error) {
                if (error.message === "401" || error.message === "429") throw error;
                failure = error;
            }
        }
        // 站点可能已保存操作，但写请求没有返回可用的确认信息。只回读，不重复提交。
        if (!confirmed(state)) {
            await currentMember();
            state = await readLike();
            if (!confirmed(state)) {
                if (failure) throw failure;
                return reply({ status: state?._bAccessorHasLiked === !liked ? "unchanged" : "failed" });
            }
        }
        reply({ status: "liked", liked, count: state._nLikeCount });
    } catch (error) {
        const status = error.message === "401" ? "guest"
            : error.message === "changed" ? "changed"
            : error.message === "429" ? "rate_limited"
            : ["403", "rejected"].includes(error.message) ? "denied" : "failed";
        reply({ status });
    }
}
