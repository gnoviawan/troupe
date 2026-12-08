use super::*;

#[test]
fn domain_separated_sha256_proofs_match_literal_vectors() {
    let client = "ab".repeat(32);
    let server = "cd".repeat(32);
    assert_eq!(proof("literal-control-key", "troupe-control-server", &client, &server),
        "56f470f9f829bab9436f26b04fd0cb6afb9464c56dbc5f816f455cd4b8729e0f");
    assert_eq!(proof("literal-control-key", "troupe-control-client", &server, &client),
        "7a3d7da49d8b39b3a1e61103c583706437d2badfd946178449696dfcb78fb896");
    assert!(!verify("literal-control-key", "troupe-control-server", &client, &server,
        "7a3d7da49d8b39b3a1e61103c583706437d2badfd946178449696dfcb78fb896"));
}

#[test]
fn expired_challenges_cannot_be_consumed() {
    let client = "ef".repeat(32);
    let server = challenge(&client).unwrap();
    PENDING.get().unwrap().lock().unwrap().get_mut(&server).unwrap().1 =
        Instant::now() - Duration::from_secs(31);
    assert!(!consume(&server, &client));
}
