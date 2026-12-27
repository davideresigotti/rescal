use anyhow::Result;
use rescal::paths::Paths;

fn main() -> Result<()> {
    let result = rescal::cli::run(Paths::from_env()?, std::env::args().collect());
    // `rescal -w | head` closes stdout early; that is not an error.
    match result {
        Err(e)
            if e.chain().any(|c| {
                c.downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::BrokenPipe)
            }) =>
        {
            Ok(())
        }
        other => other,
    }
}
