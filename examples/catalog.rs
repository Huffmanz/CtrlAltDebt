//! Generate a static, public catalog from the weekly releases, without any local device data.
use ctrl_alt_debt::{prices::Catalog, pricify};
use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut offers = Vec::new();
    let mut week = None;
    for site in pricify::SITES {
        let response = Command::new("curl")
            .args([
                "--disable",
                "-fsS",
                "--retry",
                "3",
                "--max-time",
                "30",
                "--max-filesize",
                "8388608",
            ])
            .arg(pricify::url(site))
            .output()?;
        if !response.status.success() {
            return Err(format!("Could not download {site}").into());
        }
        let batch = pricify::convert(site, &response.stdout)?;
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
