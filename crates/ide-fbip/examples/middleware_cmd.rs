//! Prints the exact middleware launch our `fbip_launch` produces, for the manual
//! start-up comparison against `startup.bat`.
fn main() {
    let home = std::path::Path::new("F:/yonyou_home/8.1");
    match ide_fbip::run::middleware_launch(home) {
        Ok(launch) => {
            println!("PROGRAM\t{}", launch.command);
            for arg in launch.args {
                println!("ARG\t{arg}");
            }
            println!("CWD\t{}", launch.cwd);
        }
        Err(e) => eprintln!("error: {e}"),
    }
}
