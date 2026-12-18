use std::path::PathBuf;
use std::{env, fs, io};

fn main() -> io::Result<()> {

    let root = "../../assets/games";

    println!("cargo:rerun-if-changed={root}");

    let mut games = Vec::new();

    for entry in fs::read_dir(root)? {

        let entry = entry?;

        if !entry.file_type()?.is_dir() {

            continue;
        }

        let dir = entry.path();

        // 复制旧文件时可能保留修改时间，单独跟踪各游戏目录的增删。
        println!("cargo:rerun-if-changed={}", dir.display());

        if dir.join("game.ini").try_exists()? {

            games.push(env::current_dir()?.join(dir));
        }
    }

    games.sort();

    let mut source = String::from("const BUILTINS: &[BuiltinGame] = &[\r\n");

    for dir in games {

        let id = dir.file_name().unwrap().to_str().expect("游戏目录名无效");

        let ini = dir.join("game.ini");

        let image = |name: &str| -> io::Result<String> {
            let path = dir.join(name);
            Ok(if path.try_exists()? {
                format!("Some(include_bytes!({path:?}))")
            } else {
                "None".to_owned()
            })
        };
        let logo = image("logo.png")?;
        let icon = image("icon.png")?;

        source.push_str(&format!(
            "    BuiltinGame {{ id: {id:?}, ini: include_str!({ini:?}), logo: {logo}, icon: {icon} }},\r\n"
        ));
    }

    source.push_str("];\r\n");

    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("games.rs");

    if fs::read_to_string(&output).is_ok_and(|previous| previous == source) {

        return Ok(());
    }

    fs::write(output, source)
}
