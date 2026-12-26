use rpassword::Expose;
use rpassword::prompt_password;

fn main() {
    println!("=== prompt_password() ===");
    match prompt_password("Password: ") {
        Ok(pass) => println!("You entered: '{}'", pass.expose()),
        Err(e) => eprintln!("Error: {}", e),
    }
}
