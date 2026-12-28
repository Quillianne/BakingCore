//! The smallest plugin that others can call.

use bakingcore_sdk::{Baking, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let baking = Baking::connect().await?;
    let mut launches: u32 = baking.load("launches").await?.unwrap_or_default();
    launches += 1;
    baking.save("launches", &launches).await?;

    baking.handle("example.echo@1/say", |text: String, caller| async move {
        if text.is_empty() {
            return Err("there is nothing to repeat".into());
        }
        Ok(format!("{} said {text}", caller.plugin))
    })?;
    baking.publish("example.echo@1/launches", &launches).await?;
    baking.ready().await?;
    baking.stopped().await;
    Ok(())
}
