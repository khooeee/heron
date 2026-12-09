use store::Store;

use crate::args::QueryArgs;

pub async fn run(args: QueryArgs) -> Result<(), String> {
    let store = Store::new(args.clickhouse.into_config()).map_err(|err| err.to_string())?;
    let output = store.sql(&args.sql).await.map_err(|err| err.to_string())?;
    if output.is_empty() {
        println!("(no rows)");
    }
    print!("{output}");
    Ok(())
}
