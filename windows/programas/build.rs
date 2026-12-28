/// Programas que só têm janelas: abertos pelo menu, não passam pelo console.
const GRAPHIC: [&str; 3] = ["gerente", "janela", "controles"];

fn main() {
    println!("cargo:rustc-link-arg-bins=/ENTRY:mainCRTStartup");
    println!("cargo:rerun-if-changed=src/bin");
    for source in std::fs::read_dir("src/bin").expect("src/bin") {
        let path = source.expect("src/bin").path();
        let name = path.file_stem().and_then(|n| n.to_str()).expect("nome de programa");
        let kind = if GRAPHIC.contains(&name) { "WINDOWS" } else { "CONSOLE" };
        println!("cargo:rustc-link-arg-bin={name}=/SUBSYSTEM:{kind}");
    }
}
