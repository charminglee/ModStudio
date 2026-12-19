use super::*;

#[test]
fn sign_in_stays_on_the_official_origin() {
    assert!(gamebanana_url(LOGIN_URL));
    assert!(gamebanana_url("https://gamebanana.com/"));
    for raw in [
        "http://gamebanana.com/",
        "https://gamebanana.com.example.org/",
        "https://gamebanana.com@other.example/",
        "https://other.example@gamebanana.com/",
        "https://gamebanana.com:8443/",
        "file:///login",
    ] {
        assert!(!gamebanana_url(raw));
    }
}

#[test]
fn only_accepts_valid_members_and_confirmed_vote_counts() {
    use GameBananaAction::{Like, Login};
    let member = json!({"status":"member","id":8,"name":"Example"});
    assert_eq!(
        parse_reply(&member, Login).unwrap(),
        GameBananaReply::Member {
            id:   8,
            name: "Example".into(),
        }
    );
    assert!(parse_reply(&json!({"status":"member","id":0,"name":"Example"}), Login).is_err());
    assert!(parse_reply(&json!({"status":"member","id":8,"name":"a\nb"}), Login).is_err());
    let like = Like {
        mod_id: 23,
        member: 8,
        liked:  true,
    };
    assert!(parse_reply(&member, like).is_err());
    let reply = json!({"status":"liked","liked":true,"count":4});
    assert_eq!(
        parse_reply(&reply, like).unwrap(),
        GameBananaReply::Liked { liked: true, count: 4 }
    );
    assert!(parse_reply(&reply, Login).is_err());
    assert!(parse_reply(&json!({"status":"liked","liked":false,"count":4}), like).is_err());
    assert!(parse_reply(&json!({"status":"liked","liked":true}), like).is_err());
    assert!(parse_reply(&json!({"status":"denied"}), like).is_err());
    assert!(parse_reply(&json!({"status":"unchanged"}), like).unwrap_err().to_string().contains("未改变"));
    assert!(parse_reply(&json!({"status":"rate_limited"}), like).unwrap_err().to_string().contains("过于频繁"));
}
