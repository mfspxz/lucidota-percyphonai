//! percy-cli — CLI: mint, hydrate, fingerprint, wear, archive, mint-for-run.
//!
//! Usage:
//!   percy-cli --db <path.redb> --log <path.jsonl> <command> [args]
//!
//! Commands:
//!   mint <seed> <env> <index>                 generate + persist a persona
//!   mint-for-run <seed> <env> <index> <run>   mint_for_run (custody-tracked)
//!   hydrate <vuuid>                           hydrate (refuses archived)
//!   fingerprint <vuuid>                       derive the browser fingerprint
//!   wear <base_vuuid> <source_vuuid> <COMP>    Kronenberg wear (prints composite)
//!   archive <vuuid> <reason>                  archive to Valhalla
//!   verify-receipts                           verify the receipt chain
//!
//! RECONSTRUCTION (2026-10-08): new in this rebuild (the mined crate had no CLI).

use percyphonai::{
    mint_for_run, ComponentType, CustodyWriter, Epigenome, Fingerprint, KronenbergEngine,
    PersonaGenerator, PersonaStore, ReceiptKind, Receipts,
};
use std::path::PathBuf;

fn usage() -> ! {
    eprintln!(
        "usage: percy-cli --db <path.redb> --log <path.jsonl> <command> [args]\n\
         commands: mint, mint-for-run, hydrate, fingerprint, wear, archive, verify-receipts"
    );
    std::process::exit(2);
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == name).map(|w| w[1].clone())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db: PathBuf = flag(&args, "--db")
        .unwrap_or_else(|| "percyphon.redb".into())
        .into();
    let log: PathBuf = flag(&args, "--log")
        .unwrap_or_else(|| "percyphon-receipts.jsonl".into())
        .into();
    let rest: Vec<String> = args
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            !(a.starts_with("--db") || a.starts_with("--log"))
                && !(*i > 0 && (args[i - 1] == "--db" || args[i - 1] == "--log"))
        })
        .map(|(_, a)| a.clone())
        .collect();
    if rest.is_empty() {
        usage();
    }
    let store = PersonaStore::open(&db)?;
    let custody = CustodyWriter::open(&log)?;

    match rest[0].as_str() {
        "mint" => {
            if rest.len() != 4 {
                eprintln!("usage: mint <seed> <env> <index>");
                std::process::exit(2);
            }
            let gen = PersonaGenerator::new(&rest[1], &rest[2]);
            let index: u32 = rest[3].parse()?;
            let persona = gen.generate(index);
            let vuuid = persona.vuuid.clone();
            store.persist(persona, &Epigenome::all_active())?;
            let stored = store.get(&vuuid)?.unwrap();
            let r = custody.record(ReceiptKind::Mint, &vuuid, "cli", &stored.slot_data_hash)?;
            println!("{}", serde_json::to_string_pretty(&stored.persona)?);
            eprintln!("minted {vuuid} receipt {}", r.hash);
        }
        "mint-for-run" => {
            if rest.len() != 5 {
                eprintln!("usage: mint-for-run <seed> <env> <index> <run_id>");
                std::process::exit(2);
            }
            let gen = PersonaGenerator::new(&rest[1], &rest[2]);
            let index: u32 = rest[3].parse()?;
            let stored = mint_for_run(&store, &custody, &gen, &rest[4], index)?;
            println!("{}", serde_json::to_string_pretty(&stored.persona)?);
            eprintln!("mint_for_run {} ok", stored.persona.vuuid);
        }
        "hydrate" => {
            if rest.len() != 2 {
                eprintln!("usage: hydrate <vuuid>");
                std::process::exit(2);
            }
            match store.hydrate(&rest[1])? {
                Some(p) => {
                    custody.record(ReceiptKind::Hydrate, &p.vuuid, "cli", "")?;
                    println!("{}", serde_json::to_string_pretty(&p)?);
                }
                None => {
                    eprintln!("persona {} not found", rest[1]);
                    std::process::exit(1);
                }
            }
        }
        "fingerprint" => {
            if rest.len() != 2 {
                eprintln!("usage: fingerprint <vuuid>");
                std::process::exit(2);
            }
            match store.hydrate(&rest[1])? {
                Some(p) => {
                    let f = Fingerprint::from_persona(&p);
                    println!("{}", serde_json::to_string_pretty(&f)?);
                }
                None => {
                    eprintln!("persona {} not found", rest[1]);
                    std::process::exit(1);
                }
            }
        }
        "wear" => {
            if rest.len() != 4 {
                eprintln!(
                    "usage: wear <base_vuuid> <source_vuuid> <FACE|VOICE|WORDS|STYLE|HANDS|MIND>"
                );
                std::process::exit(2);
            }
            let base = store
                .hydrate(&rest[1])?
                .ok_or_else(|| anyhow::anyhow!("base not found"))?;
            let source = store
                .hydrate(&rest[2])?
                .ok_or_else(|| anyhow::anyhow!("source not found"))?;
            let comp = ComponentType::parse(&rest[3])
                .ok_or_else(|| anyhow::anyhow!("unknown component {}", rest[3]))?;
            let composite = KronenbergEngine::wear(&base, &[(&source, comp)]);
            let ph = {
                use sha2::{Digest, Sha256};
                hex::encode(Sha256::digest(
                    serde_json::to_string(&composite.persona)?.as_bytes(),
                ))
            };
            custody.record(ReceiptKind::Wear, &base.vuuid, "cli", &ph)?;
            println!("{}", serde_json::to_string_pretty(&composite)?);
        }
        "archive" => {
            if rest.len() != 3 {
                eprintln!("usage: archive <vuuid> <reason>");
                std::process::exit(2);
            }
            store.archive(&rest[1], &rest[2])?;
            custody.record(ReceiptKind::Archive, &rest[1], "cli", "")?;
            eprintln!("archived {}", rest[1]);
        }
        "verify-receipts" => {
            let n = Receipts::open(&log).verify_chain()?;
            println!("receipt chain OK: {n} receipts");
        }
        other => {
            eprintln!("unknown command: {other}");
            usage();
        }
    }
    Ok(())
}
