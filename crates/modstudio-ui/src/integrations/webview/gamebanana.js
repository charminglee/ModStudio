async ({ request, member, mod, liked }) => {
    if (window !== window.top || location.origin !== "https://gamebanana.com"
        || location.pathname !== "/apiv13/Member/UiConfig") return;
    const reply = result => window.ipc.postMessage(JSON.stringify({ request, ...result }));
    const api = async (path, method = "GET") => {
        const response = await fetch("/apiv13/" + path, {
            method, credentials: "same-origin", redirect: "error", cache: "no-store",
            headers: { Accept: "application/json" }
        });
        if (!response.ok) throw new Error(String(response.status));
        const body = await response.json();
        if (body._aError || body._aErrors?.length || body._sError || body._bSuccess === false)
            throw new Error("rejected");
        return body;
    };
    try {
        const user = await api("Member/UiConfig?_sUrl=%2F");
        if (user._bIsLoggedIn === false) return reply({ status: "guest" });
        const id = Number(user._idMemberRow);
        if (!user._bIsLoggedIn || !Number.isSafeInteger(id) || id < 1) throw new Error("identity");
        if (!mod) {
            const profile = await api("Member/" + id + "?_csvProperties=_sName");
            return reply({ status: "member", id, name: profile._sName });
        }
        if (member !== id) return reply({ status: "changed" });
        const path = "Mod/" + mod;
        const result = await api(path + "/Like", liked ? "POST" : "DELETE");
        const state = typeof result._bAccessorHasLiked === "boolean" && Number.isInteger(result._nLikeCount)
            ? result : await api(path + "/ProfilePage");
        if (state._bAccessorHasLiked !== liked) throw new Error("unconfirmed");
        reply({ status: "liked", liked, count: state._nLikeCount });
    } catch (error) {
        const status = error.message === "401" ? "guest"
            : ["403", "rejected"].includes(error.message) ? "denied" : "failed";
        reply({ status });
    }
}
