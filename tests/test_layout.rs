use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{Attribute, Expr, ItemMod, Lit, Meta};
use walkdir::WalkDir;

fn test_name(name: &str) -> bool {
    matches!(name, "test" | "tests")
        || name.starts_with("test_")
        || name.ends_with("_test")
        || name.ends_with("_tests")
}

fn module_path(file: &Path, module: &ItemMod) -> PathBuf {
    for attr in &module.attrs {
        if attr.path().is_ident("path")
            && let Meta::NameValue(pair) = &attr.meta
            && let Expr::Lit(value) = &pair.value
            && let Lit::Str(path) = &value.lit
        {
            return file.parent().unwrap().join(path.value());
        }
    }
    let dir = if file.ends_with("mod.rs") || file.ends_with("lib.rs") || file.ends_with("main.rs") {
        file.parent().unwrap().to_owned()
    } else {
        file.with_extension("")
    };
    let child = dir.join(module.ident.to_string());
    let sibling = child.with_extension("rs");
    if sibling.is_file() {
        sibling
    } else {
        child.join("mod.rs")
    }
}

struct SourceCheck<'a> {
    file: &'a Path,
    tests: &'a Path,
    registered: &'a mut BTreeSet<PathBuf>,
    errors: &'a mut BTreeSet<String>,
}

impl<'ast> Visit<'ast> for SourceCheck<'_> {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if !self.file.starts_with(self.tests)
            && attr
                .path()
                .segments
                .last()
                .is_some_and(|s| s.ident == "test")
        {
            self.errors.insert(format!(
                "{}：测试函数应移到 src/tests/",
                self.file.display()
            ));
        }
    }

    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        let name = module.ident.to_string();
        let test_only = module.attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr.parse_args::<syn::Ident>().is_ok_and(|id| id == "test")
        });
        let in_tests = self.file.starts_with(self.tests);
        if !in_tests && (test_only || test_name(&name)) && (module.content.is_some() || !test_only)
        {
            self.errors.insert(format!(
                "{}：测试模块 {name} 应使用 #[cfg(test)] 并独立存放",
                self.file.display()
            ));
        }
        if (in_tests || test_only) && module.content.is_none() {
            let target = module_path(self.file, module);
            if let Ok(path) = target.canonicalize()
                && self
                    .tests
                    .canonicalize()
                    .is_ok_and(|dir| path.starts_with(dir))
            {
                self.registered.insert(path);
            } else {
                self.errors.insert(format!(
                    "{}：测试模块 {name} 应指向 src/tests/ 内的文件",
                    self.file.display()
                ));
            }
        }
        visit::visit_item_mod(self, module);
    }
}

#[test]
fn tests_stay_in_designated_directories() {
    let mut errors = BTreeSet::new();
    let mut packages = vec![PathBuf::from(".")];
    for entry in fs::read_dir("crates").unwrap() {
        let package = entry.unwrap().path();
        if package.join("Cargo.toml").is_file() {
            packages.push(package);
        }
    }
    for package in packages {
        let src = package.join("src");
        let tests = src.join("tests");
        let mut files = BTreeSet::new();
        let mut registered = BTreeSet::new();
        let sources = WalkDir::new(&src)
            .into_iter()
            .map(|entry| entry.unwrap().into_path());
        for file in sources.chain([package.join("build.rs")]) {
            if file.extension().is_none_or(|ext| ext != "rs") || !file.is_file() {
                continue;
            }
            if file.starts_with(&tests) {
                files.insert(file.canonicalize().unwrap());
            } else if test_name(&file.file_stem().unwrap().to_string_lossy())
                || file.iter().any(|p| p == "tests" || p == "test")
            {
                errors.insert(format!("{}：零散测试文件应移到 src/tests/", file.display()));
            }
            let code = fs::read_to_string(&file).unwrap();
            let syntax = syn::parse_file(&code)
                .unwrap_or_else(|err| panic!("无法解析 {}，{err}", file.display()));
            SourceCheck {
                file: &file,
                tests: &tests,
                registered: &mut registered,
                errors: &mut errors,
            }
            .visit_file(&syntax);
        }
        for path in files.difference(&registered) {
            errors.insert(format!("{}：测试文件未注册到模块树", path.display()));
        }
    }
    assert!(
        errors.is_empty(),
        "{}",
        errors.into_iter().collect::<Vec<_>>().join("\n")
    );
}
