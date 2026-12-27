use std::sync::{Arc, Mutex};

use serde_json::Value;
use st_captions::digest::{self, Llm};
use st_captions::language::Language;
use st_captions::llm::{Client, Endpoint, Exchange, Guide, Provider, Term};
use st_captions::subtitles::Line;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct Request {
    head: String,
    body: Value,
}

/// Answers each connection with the next of `replies`, written in the given pieces.
async fn serve(replies: Vec<(u16, Vec<Vec<u8>>)>) -> (String, Arc<Mutex<Vec<Request>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let log = requests.clone();
    tokio::spawn(async move {
        for (status, pieces) in replies {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            let (head, body) = loop {
                let mut buffer = [0; 4096];
                let read = socket.read(&mut buffer).await.unwrap();
                data.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&data).into_owned();
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|n| n.parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    break (head.to_owned(), body.to_owned());
                }
            };
            log.lock().unwrap().push(Request {
                head,
                body: serde_json::from_str(&body).unwrap_or(Value::Null),
            });
            socket
                .write_all(format!("HTTP/1.1 {status} X\r\nconnection: close\r\n\r\n").as_bytes())
                .await
                .unwrap();
            for piece in pieces {
                socket.write_all(&piece).await.unwrap();
                socket.flush().await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(15)).await;
            }
        }
    });
    (url, requests)
}

fn endpoint(provider: Provider, url: &str) -> Endpoint {
    Endpoint {
        provider,
        url: url.into(),
        model: "m".into(),
        key: Some("secret".into()),
    }
}

fn guide(target: &str, prompt: &str) -> Guide {
    Guide {
        target: target.into(),
        back: String::new(),
        prompt: prompt.into(),
        glossary: Vec::new(),
    }
}

#[tokio::test]
async fn openai_format_streams_text_split_inside_a_character() {
    let stream = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\n\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\"我們\"}}]}\r\n\r\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\"明天去。\"}}]}\n\ndata: {\"choices\":[]}\n\ndata: [DONE]\n\n"
        .as_bytes();
    let middle = stream
        .windows(3)
        .position(|w| w == "們".as_bytes())
        .unwrap()
        + 1;
    let (url, requests) = serve(vec![(
        200,
        vec![stream[..middle].to_vec(), stream[middle..].to_vec()],
    )])
    .await;

    let mut updates = Vec::new();
    let history = [Exchange {
        source: "佢喺邊".into(),
        translation: "他在哪裏".into(),
    }];
    let result = Client::new()
        .unwrap()
        .translate(
            &endpoint(Provider::OpenAi, &url),
            &guide("written", ""),
            &history,
            "我哋聽日去",
            |t| updates.push(t.to_owned()),
        )
        .await
        .unwrap();

    assert_eq!(result, "我們明天去。");
    assert_eq!(updates, ["我們", "我們明天去。"]);
    let request = &requests.lock().unwrap()[0];
    assert!(request.head.starts_with("POST /v1/chat/completions"));
    assert!(
        request
            .head
            .to_lowercase()
            .contains("authorization: bearer secret")
    );
    assert_eq!(request.body["reasoning_effort"], "none");
    let messages = request.body["messages"].as_array().unwrap();
    assert_eq!(
        messages
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["system", "user", "assistant", "user"]
    );
    let system = messages[0]["content"].as_str().unwrap();
    assert!(system.contains("together as one conversation"));
    assert!(messages[0]["content"].as_str().unwrap().contains("書面語"));
    assert_eq!(messages[3]["content"], "我哋聽日去");
}

#[tokio::test]
async fn anthropic_steps_down_from_unsupported_thinking_and_remembers() {
    let reject = r#"{"type":"error","error":{"type":"invalid_request_error","message":"thinking.type: disabled is not supported"}}"#;
    let stream = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"content\":[]}}\n\n\
                  event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"hmm\"}}\n\n\
                  event: ping\ndata: {\"type\":\"ping\"}\n\n\
                  event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n\
                  event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
    let ok = || (200, vec![stream.as_bytes().to_vec()]);
    let (url, requests) = serve(vec![(400, vec![reject.into()]), ok(), ok()]).await;

    let client = Client::new().unwrap();
    let endpoint = endpoint(Provider::Anthropic, &url);
    for _ in 0..2 {
        assert_eq!(
            client
                .translate(&endpoint, &guide("en", ""), &[], "你好", |_| {})
                .await
                .unwrap(),
            "Hello"
        );
    }

    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests[0].head.starts_with("POST /v1/messages"));
    assert!(
        requests[0]
            .head
            .to_lowercase()
            .contains("x-api-key: secret")
    );
    assert_eq!(requests[0].body["thinking"]["type"], "disabled");
    for retry in &requests[1..] {
        assert_eq!(retry.body["output_config"]["effort"], "low");
        assert!(retry.body.get("thinking").is_none());
        assert!(
            retry.body["system"]
                .as_str()
                .unwrap()
                .contains("natural English")
        );
    }
}

#[tokio::test]
async fn inline_thinking_is_never_shown() {
    let stream = "data: {\"choices\":[{\"delta\":{\"content\":\"<thi\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"nk>let me\"}}]}\n\n\
                  data: {\"choices\":[{\"delta\":{\"content\":\" see</think>\\n\\n好的\"}}]}\n\n";
    let (url, _) = serve(vec![(200, vec![stream.into()])]).await;
    let mut updates = Vec::new();
    let result = Client::new()
        .unwrap()
        .translate(
            &endpoint(Provider::Custom, &url),
            &guide("written", ""),
            &[],
            "好啦",
            |t| updates.push(t.to_owned()),
        )
        .await
        .unwrap();
    assert_eq!(
        (result.as_str(), updates),
        ("好的", vec!["好的".to_owned()])
    );
}

#[tokio::test]
async fn errors_are_explained() {
    let body = r#"{"error":{"message":"Incorrect API key provided"}}"#;
    let overloaded = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
    let (url, _) = serve(vec![
        (401, vec![body.into()]),
        (200, vec![overloaded.into()]),
    ])
    .await;
    let client = Client::new().unwrap();
    let endpoint = endpoint(Provider::OpenAi, &url);

    let error = client
        .translate(&endpoint, &guide("en", ""), &[], "你好", |_| {})
        .await
        .unwrap_err();
    // The captions only show the summary; the server's own words stay in the settings window.
    assert_eq!(error.to_string(), "API key 無效或沒有權限（401）");
    assert_eq!(
        format!("{error:#}"),
        "API key 無效或沒有權限（401）: Incorrect API key provided"
    );
    let error = client
        .translate(&endpoint, &guide("en", ""), &[], "你好", |_| {})
        .await
        .unwrap_err();
    assert_eq!(format!("{error:#}"), "LLM 中途出錯: Overloaded");
}

#[tokio::test]
async fn model_list_leaves_out_models_that_cannot_chat() {
    let body = r#"{"object":"list","data":[{"id":"zeta-chat"},{"id":"text-embedding-3"},{"id":"alpha-mini"},{"id":"whisper-1"}]}"#;
    let (url, requests) = serve(vec![(200, vec![body.into()])]).await;
    let models = Client::new()
        .unwrap()
        .models(&endpoint(Provider::OpenAi, &url))
        .await
        .unwrap();
    assert_eq!(models, ["alpha-mini", "zeta-chat"]);
    assert!(
        requests.lock().unwrap()[0]
            .head
            .starts_with("GET /v1/models")
    );
}

#[tokio::test]
async fn the_users_prompt_is_added_after_the_built_in_instructions() {
    let openai = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n".to_vec();
    let anthropic =
        b"data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n"
            .to_vec();
    let (url, requests) = serve(vec![
        (200, vec![openai.clone()]),
        (200, vec![anthropic]),
        (200, vec![openai]),
    ])
    .await;

    let client = Client::new().unwrap();
    for (provider, prompt) in [
        (Provider::OpenAi, "  阿Ken 譯成 Ken\n"),
        (Provider::Anthropic, "  阿Ken 譯成 Ken\n"),
        (Provider::OpenAi, " \n"),
    ] {
        client
            .translate(
                &endpoint(provider, &url),
                &guide("en", prompt),
                &[],
                "你好",
                |_| {},
            )
            .await
            .unwrap();
    }

    let requests = requests.lock().unwrap();
    let systems = [
        requests[0].body["messages"][0]["content"].as_str().unwrap(),
        requests[1].body["system"].as_str().unwrap(),
    ];
    for system in systems {
        assert!(system.starts_with("You translate live captions."));
        assert!(system.contains("natural English"));
        assert!(system.ends_with("\n\n阿Ken 譯成 Ken"));
    }
    let blank = requests[2].body["messages"][0]["content"].as_str().unwrap();
    assert!(!blank.contains("The user has set"));
}

#[tokio::test]
async fn the_dictionary_is_listed_before_the_users_prompt() {
    let reply = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n".to_vec();
    let (url, requests) = serve(vec![(200, vec![reply.clone()]), (200, vec![reply])]).await;
    let client = Client::new().unwrap();
    let endpoint = endpoint(Provider::OpenAi, &url);
    let mut guide = guide("en", "語氣正式");
    client
        .translate(&endpoint, &guide, &[], "你好", |_| {})
        .await
        .unwrap();
    for (source, translation) in [("阿Ken", "Ken"), ("港鐵", "MTR")] {
        guide.glossary.push(Term {
            source: source.into(),
            translation: translation.into(),
        });
    }
    client
        .translate(&endpoint, &guide, &[], "你好", |_| {})
        .await
        .unwrap();

    let requests = requests.lock().unwrap();
    let system = |index: usize| {
        requests[index].body["messages"][0]["content"]
            .as_str()
            .unwrap()
    };
    assert!(!system(0).contains("dictionary"));
    assert!(system(1).contains("\n\n阿Ken → Ken\n港鐵 → MTR\n\n"));
    assert!(system(1).ends_with("\n\n語氣正式"));
}

#[tokio::test]
async fn a_conversation_in_two_languages_is_translated_both_ways() {
    let reply = "data: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n";
    let captions = [
        "你聽日得唔得閒？",
        "Yes, I am free tomorrow.",
        "你好。Hello, nice to meet you.",
    ];
    // The last caption takes two.
    let replies = vec![(200, vec![reply.as_bytes().to_vec()]); 4];
    let (url, requests) = serve(replies).await;
    let client = Client::new().unwrap();
    let guide = Guide {
        back: "en".into(),
        ..guide("written", "語氣正式")
    };
    let mut translations = Vec::new();
    for caption in captions {
        let mut shown = String::new();
        let translation = client
            .translate(
                &endpoint(Provider::OpenAi, &url),
                &guide,
                &[],
                caption,
                |text| shown = text.to_owned(),
            )
            .await
            .unwrap();
        assert_eq!(shown, translation);
        translations.push(translation);
    }
    assert_eq!(translations, ["好", "好", "好 好"]);
    let requests = requests.lock().unwrap();
    let system = |index: usize| {
        requests[index].body["messages"][0]["content"]
            .as_str()
            .unwrap()
    };
    for (index, language) in [
        "natural English",
        "standard written Chinese",
        "natural English",
        "standard written Chinese",
    ]
    .into_iter()
    .enumerate()
    {
        let direction = format!("Translate this caption into {language}");
        assert!(system(index).contains(&direction), "{index}");
    }
    assert_eq!(
        requests[3].body["messages"][1]["content"],
        "Hello, nice to meet you."
    );
    assert!((0..4).all(|index| system(index).ends_with("\n\n語氣正式")));
}

#[tokio::test]
async fn redirects_are_refused_so_the_key_stays_put() {
    let (elsewhere, stolen) = serve(vec![(200, vec![])]).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = socket.read(&mut [0; 8192]).await.unwrap();
        let reply = format!(
            "HTTP/1.1 307 X\r\nlocation: {elsewhere}/messages\r\nconnection: close\r\ncontent-length: 0\r\n\r\n"
        );
        socket.write_all(reply.as_bytes()).await.unwrap();
    });
    let error = Client::new()
        .unwrap()
        .translate(
            &endpoint(Provider::Anthropic, &url),
            &guide("en", ""),
            &[],
            "你好",
            |_| {},
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("（307）"), "{error}");
    assert!(stolen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_endless_reply_is_cut_off() {
    let (url, _) = serve(vec![(200, vec![vec![b'x'; 5 << 20]])]).await;
    let error = Client::new()
        .unwrap()
        .translate(
            &endpoint(Provider::Custom, &url),
            &guide("en", ""),
            &[],
            "你好",
            |_| {},
        )
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "LLM 的回覆太長");
}

#[tokio::test]
async fn dictated_text_is_sent_alone_with_its_own_instructions() {
    let stream =
        "data: {\"choices\":[{\"delta\":{\"content\":\"聽日三點開會。\"}}]}\n\ndata: [DONE]\n\n";
    let (url, requests) = serve(vec![(200, vec![stream.into()])]).await;
    let mut updates = Vec::new();
    let result = Client::new()
        .unwrap()
        .rewrite(
            &endpoint(Provider::Custom, &url),
            "Clean it up.",
            "聽日呢三點開會",
            |text| updates.push(text.to_owned()),
        )
        .await
        .unwrap();
    assert_eq!((result.as_str(), updates.len()), ("聽日三點開會。", 1));
    let messages = requests.lock().unwrap()[0].body["messages"].clone();
    assert_eq!(
        messages,
        serde_json::json!([
            {"role": "system", "content": "Clean it up."},
            {"role": "user", "content": "聽日呢三點開會"},
        ])
    );
}

#[tokio::test]
async fn a_reply_that_was_cut_off_is_an_error() {
    for (provider, end) in [
        (
            Provider::Custom,
            r#"{"choices":[{"delta":{"content":"一半"},"finish_reason":"length"}]}"#,
        ),
        (
            Provider::Anthropic,
            r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
        ),
    ] {
        let (url, _) = serve(vec![(200, vec![format!("data: {end}\n\n").into()])]).await;
        let error = Client::new()
            .unwrap()
            .rewrite(&endpoint(provider, &url), "", "x", |_| {})
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "文字太長，LLM 未能完成回覆");
    }
}

#[tokio::test]
async fn only_a_complete_reply_may_replace_what_the_user_wrote() {
    let half = r#"{"choices":[{"delta":{"content":"一半"}}]}"#;
    let claude = r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"一半"}}"#;
    let filtered = r#"{"choices":[{"delta":{},"finish_reason":"content_filter"}]}"#;
    let refused = r#"{"type":"message_delta","delta":{"stop_reason":"refusal"}}"#;
    let failed = r#"{"choices":[{"delta":{},"finish_reason":"error"}]}"#;
    let tool = r#"{"choices":[{"delta":{"content":"。"},"finish_reason":"tool_calls"}]}"#;
    let paused = r#"{"type":"message_delta","delta":{"stop_reason":"pause_turn"}}"#;
    let message_stop = r#"{"type":"message_stop"}"#;
    let stopped = r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#;
    let finished = r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"}}"#;
    let (open_ai, anthropic) = (Provider::Custom, Provider::Anthropic);
    let stopped_midway = Err("LLM 的回覆中途停止，未能確定是否完整");
    let declined = Err("LLM 拒絕完成這個回覆");
    for (provider, events, expected) in [
        (open_ai, vec![half], stopped_midway),
        (anthropic, vec![claude], stopped_midway),
        (
            open_ai,
            vec![half, "{\"choices\":[{", stopped],
            stopped_midway,
        ),
        (open_ai, vec![half, failed], stopped_midway),
        (open_ai, vec![half, failed, "[DONE]"], stopped_midway),
        (open_ai, vec![half, tool, stopped, "[DONE]"], stopped_midway),
        (
            anthropic,
            vec![claude, paused, message_stop],
            stopped_midway,
        ),
        (open_ai, vec![half, filtered, "[DONE]"], declined),
        (anthropic, vec![claude, refused], declined),
        (open_ai, vec![half, stopped], Ok("一半")),
        (open_ai, vec![half, "[DONE]"], Ok("一半")),
        (anthropic, vec![claude, finished, message_stop], Ok("一半")),
    ] {
        let stream: String = events
            .iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect();
        let (url, _) = serve(vec![(200, vec![stream.into()])]).await;
        let reply = Client::new()
            .unwrap()
            .rewrite(&endpoint(provider, &url), "", "x", |_| {})
            .await
            .map_err(|error| error.to_string());
        assert_eq!(
            reply.as_deref().map_err(String::as_str),
            expected,
            "{events:?}"
        );
    }
}

/// A client that may only send until the server has got this many requests.
fn until(count: usize, requests: &Arc<Mutex<Vec<Request>>>) -> Client {
    let requests = requests.clone();
    Client::new()
        .unwrap()
        .only_while(move || requests.lock().unwrap().len() < count)
}

fn says(text: &str) -> (u16, Vec<Vec<u8>>) {
    let event =
        serde_json::json!({"choices": [{"delta": {"content": text}, "finish_reason": "stop"}]});
    (200, vec![format!("data: {event}\n\n").into()])
}

#[tokio::test]
async fn nothing_more_of_a_file_is_sent_once_it_is_turned_off() {
    let numbered = |count: usize| {
        let lines: Vec<_> = (1..=count).map(|line| format!("{line}|x")).collect();
        says(&lines.join("\n"))
    };
    let lines = |text: &str| -> Vec<Line> {
        (0..21)
            .map(|index| Line {
                text: format!("{text}{index}"),
                ..Line::default()
            })
            .collect()
    };
    // The next batch; the halves of one that was mixed up; another try after a failure.
    for (first, translated) in [
        (numbered(20), 20),
        (says("mixed up"), 0),
        ((500, vec![b"busy".to_vec()]), 0),
    ] {
        let (url, requests) = serve(vec![first, numbered(1), numbered(1)]).await;
        let llm = Llm {
            client: until(1, &requests),
            endpoint: endpoint(Provider::Custom, &url),
        };
        let mut lines = lines("第");
        let result = digest::translate(&llm, &guide("en", ""), &mut lines, |_, _| {}).await;
        assert!(result.is_err());
        assert_eq!(requests.lock().unwrap().len(), 1);
        let done = lines.iter().filter(|line| !line.translation.is_empty());
        assert_eq!(done.count(), translated, "what was done stays");
        assert!(lines.iter().all(|line| line.text.starts_with('第')));
    }
    // The next part of a summary, and putting the parts together.
    let long = "很長的一句說話。".repeat(1000);
    for sent in [1, 2] {
        let (url, requests) = serve(vec![says("一"), says("二"), says("三")]).await;
        let llm = Llm {
            client: until(sent, &requests),
            endpoint: endpoint(Provider::Custom, &url),
        };
        let guide = guide("en", "");
        let result = digest::summarize(&llm, &guide, Language::Chinese, &long, |_| {}).await;
        assert!(result.is_err());
        assert_eq!(requests.lock().unwrap().len(), sent);
    }
}

#[tokio::test]
async fn a_caption_that_takes_several_requests_can_be_stopped_in_between() {
    // Another way to turn thinking off, and the other half of a conversation.
    for (first, text) in [
        ((400, vec![b"{}".to_vec()]), "你好"),
        (says("Hello."), "你好。Hello, nice to meet you today."),
    ] {
        let (url, requests) = serve(vec![first, says("x")]).await;
        let mut guide = guide("written", "");
        guide.back = "en".into();
        let result = until(1, &requests)
            .translate(&endpoint(Provider::OpenAi, &url), &guide, &[], text, |_| {})
            .await;
        assert_eq!(
            result.unwrap_err().to_string(),
            "設定已更改，所以沒有再傳送文字"
        );
        assert_eq!(requests.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn what_one_provider_accepts_says_nothing_about_another() {
    let no = || (400, vec![b"{}".to_vec()]);
    let (url, requests) = serve(vec![no(), no(), no(), says("a"), says("b")]).await;
    let client = Client::new().unwrap();
    // The same server and model, first as a custom one with four levels and then with two.
    for provider in [Provider::Custom, Provider::DeepSeek] {
        client
            .translate(
                &endpoint(provider, &url),
                &guide("en", ""),
                &[],
                "你好",
                |_| {},
            )
            .await
            .unwrap();
    }
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[4].body["thinking"]["type"], "disabled");
}
