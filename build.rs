fn main() {
    #[cfg(windows)]
    {
        let version = env!("CARGO_PKG_VERSION");
        let mut res = winresource::WindowsResource::new();
        res.set("ProductName", "Rile");
        res.set("FileDescription", "Rile");
        res.set("ProductVersion", version);
        res.set("FileVersion", version);
        res.compile().expect("compile Windows version info");
    }
}
