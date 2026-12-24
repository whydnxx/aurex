//! Lists lighting hardware without changing any light: `cargo run -p aurex-drivers --example probe`

use aurex_drivers::{
    UsbBackend, UsbDriver,
    aura::{Aura, Board, Link},
};

fn main() -> anyhow::Result<()> {
    for p in UsbBackend::new(vec![])?.ports() {
        let (v, d) = p.id();
        println!("{v:04X}:{d:04X}  {:04X}/{:04X}  {}", p.hid.usage_page(), p.hid.usage(), p.product());
        if Aura.matches(&p) {
            println!("    {:?}", Board::read(&mut Link::new(p.open()?)));
        }
    }
    Ok(())
}
