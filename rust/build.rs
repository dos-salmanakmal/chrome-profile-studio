// The icon, version and details Windows shows for the .exe.
fn main() {
    println!("cargo:rerun-if-changed=../assets/app.ico");
    let mut details = winresource::WindowsResource::new();
    details
        .set_icon("../assets/app.ico")
        .set("ProductName", "Chrome Profile Studio")
        .set("FileDescription", "Chrome Profile Studio")
        .set("LegalCopyright", "Copyright (c) dos-salmanakmal");
    if let Err(error) = details.compile() {
        println!("cargo:warning=the .exe has no icon: {error}");
    }
}
