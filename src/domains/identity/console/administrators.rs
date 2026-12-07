use super::super::actions::administrators::{create_administrator, promote_administrator};
use laravel::{
    console::{Console, command},
    hash::Password,
};

/// Create a verified local administrator, with a hidden password prompt.
#[command("user:create-admin")]
async fn create_admin(console: &mut Console) -> laravel::Result<()> {
    let name = console.ask("Name").required(true).await?;
    let email = console.ask("Email").required(true).await?;
    let password = console
        .password("Password (at least 12 characters)")
        .required(true)
        .await?;
    let confirmation = console.password("Repeat password").required(true).await?;
    if password != confirmation {
        return Err(laravel::abort_with(422, "Passwords do not match."));
    }
    if !console
        .confirm("Create a verified administrator?")
        .default(false)
        .await?
    {
        return Ok(());
    }
    let id = create_administrator(name, email, Password::from(password)).await?;
    console.success(format!("Verified administrator created: user {id}."));
    Ok(())
}

/// Promote an existing local account; explicitly opt into manual verification.
#[command("user:promote-admin")]
async fn promote_admin(
    email: String,
    #[arg(long)] verify: bool,
    #[arg(long)] confirm: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if !confirm {
        return Err(laravel::abort_with(400, "Explicit --confirm required."));
    }
    let id = promote_administrator(email, verify).await?;
    console.success(format!("Verified administrator: user {id}."));
    Ok(())
}
