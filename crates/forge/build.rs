//! Registers vendored GraphQL schemas for `cynic` when `github-graphql` is
//! enabled.

#[cfg(feature = "github-graphql")]
use std::error::Error;

#[cfg(feature = "github-graphql")]
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=graphql/schema.docs.graphql");
    let _ = cynic_codegen::register_schema("github")
        .from_sdl_file("graphql/schema.docs.graphql")?
        .as_default();
    Ok(())
}

#[cfg(not(feature = "github-graphql"))]
const fn main() {}
