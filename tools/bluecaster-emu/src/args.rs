use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use bt_virtual_controller::BdAddr;

pub const USAGE: &str = "\
bluecaster-emu --controller PORT ADDRESS [--capture FILE] [--secure-connections] [--controller ...]
               [--control [HOST:]PORT] [--token TOKEN]

  --controller PORT ADDRESS  a virtual adapter with this Bluetooth address, served on 127.0.0.1:PORT (0: any free port)
  --capture FILE             writes the HCI traffic of the adapter before it to a .pklg file, with addresses and keys
  --secure-connections       the adapter before it supports Secure Connections
  --control [HOST:]PORT      serves the control channel there (0: any free port)
  --token TOKEN              what a control client has to know (or BLUECASTER_EMU_TOKEN); needed for any HOST but this PC

Prints READY and the ports in use once hosts can connect.";

const TOKEN_VARIABLE: &str = "BLUECASTER_EMU_TOKEN";
const MIN_TOKEN: usize = 12;

#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub controllers: Vec<Controller>,
    pub control: Option<SocketAddr>,
    pub token: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Controller {
    pub port: u16,
    pub address: BdAddr,
    pub capture: Option<PathBuf>,
    pub secure_connections: bool,
}

/// None: the usage was asked for
pub fn parse(args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut args = args;
    let mut parsed = Args { controllers: Vec::new(), control: None, token: std::env::var(TOKEN_VARIABLE).ok() };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg}: a value is missing"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--controller" => {
                let (port, address) = (value()?, value()?);
                let port = port.parse().map_err(|_| format!("{port}: not a port"))?;
                let address = address.parse()?;
                parsed.controllers.push(Controller { port, address, capture: None, secure_connections: false });
            }
            "--control" => parsed.control = Some(control_address(&value()?)?),
            "--token" => parsed.token = Some(value()?),
            "--capture" | "--secure-connections" => {
                let path = if arg == "--capture" { Some(value()?.into()) } else { None };
                let last =
                    parsed.controllers.last_mut().ok_or_else(|| format!("{arg} belongs after a --controller"))?;
                match path {
                    Some(path) => last.capture = Some(path),
                    None => last.secure_connections = true,
                }
            }
            _ => return Err(format!("{arg}: unknown argument")),
        }
    }
    if parsed.controllers.is_empty() {
        return Err("no --controller given".into());
    }
    if parsed.token.as_ref().is_some_and(|t| t.len() < MIN_TOKEN) {
        return Err(format!("the token is too short: use {MIN_TOKEN} characters or more"));
    }
    match parsed.control {
        Some(address) if !address.ip().is_loopback() && parsed.token.is_none() => {
            Err(format!("a control channel on {} needs a token (--token or {TOKEN_VARIABLE})", address.ip()))
        }
        _ => Ok(Some(parsed)),
    }
}

fn control_address(text: &str) -> Result<SocketAddr, String> {
    if let Ok(port) = text.parse() {
        return Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port));
    }
    let text = text.replacen("localhost:", "127.0.0.1:", 1);
    text.parse().map_err(|_| format!("{text}: neither a port nor an IP address and a port"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Result<Option<Args>, String> {
        parse(text.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn options_belong_to_the_controller_before_them() {
        let args = of("--controller 9001 00:A2:D0:00:00:01 --controller 0 00:A2:D0:00:00:04 --capture b.pklg \
                       --secure-connections --control 9100")
        .unwrap()
        .unwrap();
        assert_eq!(args.controllers[0].capture, None);
        assert!(!args.controllers[0].secure_connections);
        assert_eq!(args.controllers[1].capture, Some("b.pklg".into()));
        assert!(args.controllers[1].secure_connections);
        assert_eq!(args.control, Some("127.0.0.1:9100".parse().unwrap()));
    }

    #[test]
    fn only_this_pc_controls_it_without_a_token() {
        let begin = "--controller 0 00:A2:D0:00:00:01 --control";
        assert!(of(&format!("{begin} localhost:0")).is_ok());
        assert!(of(&format!("{begin} [::1]:0")).is_ok());
        assert!(of(&format!("{begin} 0.0.0.0:0")).is_err());
        assert!(of(&format!("{begin} 0.0.0.0:0 --token short")).is_err());
        assert!(of(&format!("{begin} 0.0.0.0:0 --token long-enough-token")).is_ok());
    }

    #[test]
    fn wrong_arguments_are_told() {
        for wrong in ["", "--capture x", "--controller 9001", "--controller x 00:A2:D0:00:00:01", "--other"] {
            assert!(of(wrong).is_err(), "{wrong}");
        }
        assert_eq!(of("--help"), Ok(None));
    }
}
