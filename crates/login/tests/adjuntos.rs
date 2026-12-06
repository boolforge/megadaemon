// ! The attachments of the conversations: the extraction and the manifest.

use megadaemon_login::adjuntos::{attachments_of_export, manifest, manifest_jsonl, with_bytes};

const EXPORT: &str = r#"{
  "personal_information": { "user_id": 111, "first_name": "Owner" },
  "chats": {
    "list": [
      {
        "name": "Jane Doe",
        "type": "personal_chat",
        "id": 222,
        "messages": [
          { "id": 1, "type": "message", "from": "Owner", "from_id": "user111", "text": "hello" },
          {
            "id": 2,
            "type": "message",
            "from": "Jane Doe",
            "from_id": "user222",
            "file": "files/report.pdf",
            "media_type": "application/pdf",
            "text": ""
          },
          {
            "id": 3,
            "type": "message",
            "from": "Owner",
            "from_id": "user111",
            "photo": "photos/photo_1.jpg",
            "media_type": "image/jpeg",
            "text": ""
          }
        ]
      }
    ]
  }
}"#;

# [test]
fn the_export_gives_the_attachments_of_both_parties() {
    let adjuntos = attachments_of_export(EXPORT);
    assert_eq!(adjuntos.len(), 2);
    assert_eq!(adjuntos[0].file_name(), "report.pdf");
    assert_eq!(adjuntos[0].from, "peer", "the other party sent it");
    assert_eq!(adjuntos[0].author, "Jane Doe");
    assert_eq!(adjuntos[0].conversation, "Jane Doe (222)");
    assert_eq!(adjuntos[1].file_name(), "photo_1.jpg");
    assert_eq!(adjuntos[1].from, "user", "the owner sent it");
}

# [test]
fn the_bytes_come_with_their_hash_and_their_text() {
    let mut adjuntos = attachments_of_export(EXPORT);
    with_bytes(&mut adjuntos[0], b"%PDF-1.4 the report");
    assert_eq!(adjuntos[0].bytes, 19);
    assert_eq!(adjuntos[0].sha256.len(), 64);
    assert_eq!(adjuntos[0].state, "extracted");
    assert_eq!(adjuntos[0].text, "%PDF-1.4 the report");
}

# [test]
fn the_manifest_is_for_an_llm_and_says_who_and_which_account() {
    let mut adjuntos = attachments_of_export(EXPORT);
    for a in adjuntos.iter_mut() {
        a.account = "telegram::owner@example.com".to_string();
    }
    with_bytes(&mut adjuntos[1], b"\xff\xd8\xff bytes");
    let md = manifest(&adjuntos, "telegram::owner@example.com");
    assert!(md.contains("# Attachments"));
    assert!(md.contains("telegram::owner@example.com"));
    assert!(md.contains("Jane Doe (222)"));
    assert!(md.contains("report.pdf"));
    assert!(md.contains("photo_1.jpg"));
    assert!(md.contains("peer"), "the manifest says who sent it");
    assert!(md.contains("user"), "the manifest says who sent it");
    let jsonl = manifest_jsonl(&adjuntos);
    assert_eq!(jsonl.lines().count(), 2);
    assert!(jsonl.contains("\"from\":\"peer\""));
}

# [test]
fn a_broken_export_gives_no_attachments() {
    assert!(attachments_of_export("not json").is_empty());
    assert!(attachments_of_export("{}").is_empty());
}
