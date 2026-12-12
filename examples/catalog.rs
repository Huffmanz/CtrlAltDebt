//! Generate a static, public catalog from the weekly releases, without any local device data.
use ctrl_alt_debt::{prices::Catalog, pricify};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Expected directory of weekly JSON files")?,
    );
    let mut offers = Vec::new();
    let mut week = None;
    for site in pricify::SITES {
        let data = fs::read(dir.join(format!("{site}.json")))?;
        let batch = pricify::convert(site, &data)?;
        let date = batch
            .iter()
            .find(|o| o.source == "Pricify weekly")
            .ok_or("No weekly offers")?
            .retrieved;
        if week.replace(date).is_some_and(|old| old != date) {
            return Err("Inconsistent release weeks".into());
        }
        eprintln!("{site}: {} offers", batch.len());
        offers.extend(batch);
    }
    serde_json::to_writer(std::io::stdout(), &Catalog::UsUsd(offers))?;
    Ok(())
}
