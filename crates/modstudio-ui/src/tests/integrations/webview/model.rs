use super::*;

#[test]
fn only_latest_model_and_its_name_can_be_retrieved() {
    let protocol = ModelProtocol {
        store: ModelStore::default(),
        assets: PathBuf::new(),
        html: String::new(),
    };
    let latest = || {
        let response = protocol.response("/latest.json");
        serde_json::from_slice::<serde_json::Value>(response.body()).unwrap()
    };
    assert!(latest().is_null());
    let name = "模型「A」\n\"";
    let script = protocol.store.publish(name, vec![1, 2, 3]);
    let first = latest();
    assert_eq!(first["name"], name);
    assert!(script.contains(&first.to_string()));
    let first_path = first["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://modstudio.localhost")
        .unwrap();
    assert_eq!(protocol.response(first_path).body().as_ref(), [1, 2, 3]);
    protocol.store.publish("B", vec![4, 5]);
    assert_eq!(protocol.response(first_path).status(), 404);
    let second = latest();
    assert_eq!(second["name"], "B");
    let second_path = second["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://modstudio.localhost")
        .unwrap();
    assert_eq!(protocol.response(second_path).body().as_ref(), [4, 5]);
}
