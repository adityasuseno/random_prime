mod bigint;
mod prime;

use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::process;

use prime::{Csprng, generate_random_prime};

struct CliArgs {
    digits: usize,
    count: usize,
}

fn print_usage(program: &str) {
    eprintln!(
        "Usage: {program} [OPTIONS] <DIGITS>\n\
         \n\
         Generate random prime number(s) with an arbitrary number of decimal digits.\n\
         \n\
         Arguments:\n\
           <DIGITS>              Number of decimal digits (>= 1)\n\
         \n\
         Options:\n\
           -d, --digits <DIGITS> Number of decimal digits (>= 1)\n\
           -n, --count <COUNT>   Number of primes to generate (default: 1)\n\
           -h, --help            Print help information"
    );
}

fn parse_positive_usize(raw: &str, name: &str) -> Result<usize, String> {
    let val: usize = raw
        .trim()
        .parse()
        .map_err(|_| format!("invalid {name} '{raw}': expected a positive integer"))?;
    if val == 0 {
        return Err(format!("invalid {name} '0': must be at least 1"));
    }
    Ok(val)
}

fn read_digits_from_stdin() -> Result<Option<usize>, String> {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        eprint!("Enter number of digits: ");
        let _ = io::stderr().flush();
    }
    let mut line = String::new();
    let bytes = stdin
        .lock()
        .read_line(&mut line)
        .map_err(|e| format!("failed to read from stdin: {e}"))?;
    if bytes == 0 {
        return Ok(None);
    }
    parse_positive_usize(&line, "digits").map(Some)
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut args = env::args();
    let program = args
        .next()
        .unwrap_or_else(|| "random_prime".to_string());

    let mut digits: Option<usize> = None;
    let mut count: usize = 1;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage(&program);
                return Ok(None);
            }
            "-d" | "--digits" => {
                let val = args
                    .next()
                    .ok_or_else(|| format!("missing value for {arg}"))?;
                if digits.is_some() {
                    return Err("digits specified multiple times".to_string());
                }
                digits = Some(parse_positive_usize(&val, "digits")?);
            }
            "-n" | "--count" => {
                let val = args
                    .next()
                    .ok_or_else(|| format!("missing value for {arg}"))?;
                count = parse_positive_usize(&val, "count")?;
            }
            s if s.starts_with("--digits=") => {
                if digits.is_some() {
                    return Err("digits specified multiple times".to_string());
                }
                digits = Some(parse_positive_usize(&s["--digits=".len()..], "digits")?);
            }
            s if s.starts_with("--count=") => {
                count = parse_positive_usize(&s["--count=".len()..], "count")?;
            }
            s if s.starts_with('-') => {
                return Err(format!("unknown option '{s}'"));
            }
            positional => {
                if digits.is_some() {
                    return Err(format!("unexpected argument '{positional}'"));
                }
                digits = Some(parse_positive_usize(positional, "digits")?);
            }
        }
    }

    let digits = match digits {
        Some(d) => d,
        None => match read_digits_from_stdin()? {
            Some(d) => d,
            None => {
                print_usage(&program);
                return Err("missing required <DIGITS> argument".to_string());
            }
        },
    };

    Ok(Some(CliArgs { digits, count }))
}

fn run() -> Result<(), String> {
    let Some(cli) = parse_args()? else {
        return Ok(());
    };

    let mut rng = Csprng::new().map_err(|e| format!("failed to initialize RNG: {e}"))?;
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for _ in 0..cli.count {
        let prime = generate_random_prime(cli.digits, &mut rng)
            .map_err(|e| format!("failed to generate prime: {e}"))?;
        writeln!(out, "{prime}").map_err(|e| format!("failed to write output: {e}"))?;
    }
    out.flush()
        .map_err(|e| format!("failed to flush output: {e}"))?;
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}
