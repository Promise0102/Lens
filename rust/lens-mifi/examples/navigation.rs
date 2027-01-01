// Browser simulations inject the production bridge without starting WiFi.exe.
#[path = "../src/navigation.rs"]
mod navigation;

fn main() {
    print!("{}", navigation::bridge());
}
