//! Close duplicates command.
//!
//! Closes duplicate GitHub issues by calling the PowerFixer server endpoint.

use crate::config;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

#[derive(Debug, Serialize)]
struct CloseDuplicatesRequest {
    canonical_issue_number: u32,
    duplicate_issue_numbers: Vec<u32>,
    repo: String,
    github_token: String,
}

#[derive(Debug, Deserialize)]
struct IssueCloseResult {
    issue_number: u32,
    success: bool,
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CloseDuplicatesResponse {
    success: bool,
    results: Vec<IssueCloseResult>,
    message: String,
}

pub fn run_close_dupes(
    canonical: u32,
    dupes: Vec<u32>,
    repo: Option<String>,
    server_url: String,
    auth_token: Option<String>,
    github_token: String,
) -> Result<(), String> {
    let repo = repo.unwrap_or_else(config::default_repo);

    println!("\n📋 Close Duplicate Issues");
    println!("========================");
    println!("Canonical issue: #{}", canonical);
    println!(
        "Duplicates: {}",
        dupes
            .iter()
            .map(|n| format!("#{}", n))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!("Repository: {}", repo);
    println!();

    // Ask for confirmation
    print!(
        "Are you sure you want to close these {} duplicate issues? (y/N): ",
        dupes.len()
    );
    io::stdout().flush().unwrap();

    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap();
    let input = input.trim().to_lowercase();

    if input != "y" && input != "yes" {
        println!("Aborted.");
        return Ok(());
    }

    println!("\nClosing duplicates via PowerFixer server...\n");

    let request = CloseDuplicatesRequest {
        canonical_issue_number: canonical,
        duplicate_issue_numbers: dupes.clone(),
        repo: repo.clone(),
        github_token,
    };

    let client = reqwest::blocking::Client::new();
    let url = format!("{}/api/v1/dedupe/close-duplicates", server_url);

    let mut request_builder = client.post(&url).json(&request);

    if let Some(token) = auth_token {
        request_builder = request_builder.header("Authorization", format!("Bearer {}", token));
    }

    let response = request_builder
        .send()
        .map_err(|e| format!("Failed to send request: {}", e))?;

    if !response.status().is_success() {
        let status = response.status();
        let body = response
            .text()
            .unwrap_or_else(|_| "Could not read response body".to_string());
        return Err(format!("Server returned error {}: {}", status, body));
    }

    let result: CloseDuplicatesResponse = response
        .json()
        .map_err(|e| format!("Failed to parse response: {}", e))?;

    // Display results
    println!("Results:");
    println!("--------");
    for res in &result.results {
        if res.success {
            println!("✅ #{} - Closed successfully", res.issue_number);
        } else {
            println!(
                "❌ #{} - Failed: {}",
                res.issue_number,
                res.error.as_deref().unwrap_or("Unknown error")
            );
        }
    }

    println!();
    println!("{}", result.message);

    if result.success {
        Ok(())
    } else {
        Err("Some issues failed to close".to_string())
    }
}
