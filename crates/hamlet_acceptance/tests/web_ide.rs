//! The web IDE of the Files panel: one server for each hamlet, on
//! the folders it works on and, read-only, those it worked on before,
//! started anew when they change, and drawn in the window's colours.
//!
//! A Linux sandbox's network is its own, which the window does not
//! reach, so the web IDE does not run there (docs/sandbox.md).
#![cfg(not(target_os = "linux"))]

use std::collections::BTreeMap;

use hamlet_acceptance::*;
use hamlet_protocol::client::*;
use url::Url;

/// The query of the web IDE's address for `hamlet`.
async fn opened(
    chief: &mut Client,
    hamlet: &str,
) -> BTreeMap<String, String> {
    opened_in(chief, hamlet, None).await
}

/// The query of the web IDE's address for `hamlet`, asked in
/// `theme`.
async fn opened_in(
    chief: &mut Client,
    hamlet: &str,
    theme: Option<WebIdeTheme>,
) -> BTreeMap<String, String> {
    let answer = chief
        .ask(|id| {
            ClientMessage::WebIde(WebIde {
                hamlet: hamlet.into(),
                id,
                theme,
            })
        })
        .await;
    let ServerMessage::Reply(reply) = answer else {
        panic!("a web IDE got {answer:?}");
    };
    assert_eq!(reply.kind, ReplyKind::Address, "{}", reply.text);
    Url::parse(&reply.text)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

/// The roots an address's query lists, with whether each is past.
fn roots(query: &BTreeMap<String, String>) -> Vec<(String, bool)> {
    let roots: Vec<serde_json::Value> =
        serde_json::from_str(&query["roots"]).unwrap();
    roots
        .into_iter()
        .map(|root| {
            (
                root["path"].as_str().unwrap().to_owned(),
                root["past"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn the_web_ide_shows_every_folder_and_those_dropped_read_only()
{
    let home = Home::new();
    let (app, docs) =
        (home.side().join("app"), home.side().join("docs"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&docs).unwrap();
    let (app, docs) =
        (app.display().to_string(), docs.display().to_string());
    let program = env!("CARGO_BIN_EXE_web_ide_stub");
    let mut env = QUIET.to_vec();
    env.push(("HAMLET_WEB_IDE", program));
    let mut s = Session::start_in(home, Faux::new(), &env).await;
    let ada = s.found("shop", "ada", "run the shop").await;
    let shop = s.chief.hamlet_id("shop");

    // One folder opens as it is.
    s.chief.command(ada, &format!("/folder add {app}")).await;
    let one = opened(&mut s.chief, &shop).await;
    assert_eq!(one.get("folder"), Some(&app));
    assert!(!one.contains_key("workspace"));
    assert_eq!(
        opened(&mut s.chief, &shop).await,
        one,
        "kept running"
    );

    // A second makes a workspace, on a server started anew.
    s.chief.command(ada, &format!("/folder add {docs}")).await;
    let two = opened(&mut s.chief, &shop).await;
    assert!(!two.contains_key("folder"));
    assert_ne!(two["tkn"], one["tkn"]);
    assert_eq!(
        roots(&two),
        [(app.clone(), false), (docs.clone(), false)]
    );
    let file: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&two["workspace"]).unwrap(),
    )
    .unwrap();
    assert_eq!(file["folders"].as_array().unwrap().len(), 2);

    // One dropped shows after the rest, read-only.
    s.chief.command(ada, &format!("/folder drop {app}")).await;
    let dropped = opened(&mut s.chief, &shop).await;
    assert_eq!(roots(&dropped), [(docs, false), (app.clone(), true)]);
    let file: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&dropped["workspace"]).unwrap(),
    )
    .unwrap();
    assert_eq!(
        file["settings"]["files.readonlyInclude"],
        serde_json::json!({ format!("{app}/**"): true })
    );
}

/// A theme whose editor is `background`.
fn theme(dark: bool, background: &str) -> WebIdeTheme {
    WebIdeTheme {
        dark,
        colors: BTreeMap::from([(
            "editor.background".to_owned(),
            background.to_owned(),
        )]),
        tokens: vec![TokenColor {
            scope: vec!["comment".into()],
            foreground: Some("#808080".into()),
            font_style: Some("italic".into()),
        }],
    }
}

#[tokio::test]
async fn the_web_ide_takes_the_window_s_colours_where_it_stands() {
    let home = Home::new();
    let (app, docs) =
        (home.side().join("app"), home.side().join("docs"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&docs).unwrap();
    let program = env!("CARGO_BIN_EXE_web_ide_stub");
    let mut env = QUIET.to_vec();
    env.push(("HAMLET_WEB_IDE", program));
    let mut s = Session::start_in(home, Faux::new(), &env).await;
    let ada = s.found("shop", "ada", "run the shop").await;
    let shop = s.chief.hamlet_id("shop");
    for folder in [&app, &docs] {
        let folder = folder.display();
        s.chief.command(ada, &format!("/folder add {folder}")).await;
    }
    // The server keeps its settings beside the workspace.
    let settings = |query: &BTreeMap<String, String>| {
        let file = std::path::Path::new(&query["workspace"])
            .with_file_name("data/Machine/settings.json");
        serde_json::from_str::<serde_json::Value>(
            &std::fs::read_to_string(file).unwrap(),
        )
        .unwrap()
    };

    let dark =
        opened_in(&mut s.chief, &shop, Some(theme(true, "#101010")))
            .await;
    let first = settings(&dark);
    assert_eq!(first["window.autoDetectColorScheme"], false);
    assert_eq!(first["workbench.colorTheme"], "Hamlet Lamplight");
    assert_eq!(
        first["workbench.colorCustomizations"]["editor.background"],
        "#101010"
    );
    assert_eq!(
        first["editor.tokenColorCustomizations"]["textMateRules"],
        serde_json::json!([{
            "scope": ["comment"],
            "settings": { "foreground": "#808080", "fontStyle": "italic" },
        }])
    );

    let light =
        opened_in(&mut s.chief, &shop, Some(theme(false, "#fafafa")))
            .await;
    assert_eq!(light, dark, "the same server, at the same address");
    let second = settings(&light);
    assert_eq!(second["workbench.colorTheme"], "Hamlet Parchment");
    assert_eq!(
        second["workbench.colorCustomizations"]["editor.background"],
        "#fafafa"
    );

    let none = opened(&mut s.chief, &shop).await;
    assert_eq!(none, dark);
    assert_eq!(settings(&none), second, "kept without a theme");
}
