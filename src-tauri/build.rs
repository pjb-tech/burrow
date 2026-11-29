fn main() {
    // Third-party license notices: release builds generate THIRD-PARTY-LICENSES.html with cargo-about first (see
    // release.yml); other builds embed a short pointer instead.
    println!("cargo:rerun-if-changed=THIRD-PARTY-LICENSES.html");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("licenses.html");
    let text = std::fs::read_to_string("THIRD-PARTY-LICENSES.html").unwrap_or_else(|_| {
        "<!DOCTYPE html><meta charset=\"utf-8\"><title>Burrow - third-party licenses</title>\
         <p>This build doesn't include the license list. Generate it with <code>cargo about generate about.hbs \
         -o THIRD-PARTY-LICENSES.html</code> in <code>src-tauri</code>, or see THIRD-PARTY-LICENSES.html on any \
         <a href=\"https://github.com/pjb-tech/burrow/releases\">Burrow release</a>.</p>".to_string()
    });
    std::fs::write(out, text).unwrap();
    tauri_build::build()
}
