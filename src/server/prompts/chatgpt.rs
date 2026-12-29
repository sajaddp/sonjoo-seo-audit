//! Open-source Sign in with ChatGPT. Only registration identifiers survive a restart.
//! https://developers.openai.com/siwc/token-sharing-open-source/sign-in/
use super::*;
use anyhow::bail;
use aws_lc_rs::signature;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::blocking::Client;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(in crate::server) const CALLBACK: &str = "/auth/chatgpt/callback";
const ISSUER: &str = "https://auth.openai.com";
const RESOURCE: &str = "https://api.openai.com/v1";
const REGISTER: &str = "dynamic_agent_client";
const BAD_TOKEN: &str = "Enter a valid ChatGPT plan access token or sign in with ChatGPT.";
const SIGN_IN: &str = "Reconnect ChatGPT in Settings.";

#[derive(Serialize, Deserialize)]
struct Host {
    id: String,
    // Each issued client is bound to one account and workspace. Store no email or tokens.
    registrations: Vec<Registration>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Registration {
    client_id: String,
    subject_hash: String,
}

impl Host {
    fn load(app: &App) -> Result<Self> {
        match std::fs::read(app.store.path.with_extension("chatgpt.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let host = Host {
                    id: uuid::Uuid::new_v4().urn().to_string(),
                    registrations: vec![],
                };
                host.save(app)?;
                Ok(host)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, app: &App) -> Result<()> {
        let path = app.store.path.with_extension("chatgpt.json");
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context(SIGN_IN)?)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(path)?;
        Ok(())
    }
}

pub(super) fn accounts(app: &App) -> Result<Value> {
    Ok(json!(Host::load(app)?.registrations.len()))
}

pub(super) struct Pending {
    started: Instant,
    state: String,
    nonce: String,
    verifier: String,
    redirect: String,
    registration: Option<Registration>,
}

impl Pending {
    fn new(port: u16, registration: Option<Registration>) -> Self {
        let random = || B64.encode(rand::random::<[u8; 32]>());
        Self {
            started: Instant::now(),
            state: random(),
            nonce: random(),
            verifier: random(),
            redirect: format!("http://127.0.0.1:{port}{CALLBACK}"),
            registration,
        }
    }

    fn authorize(&self, host: &str) -> url::Url {
        let mut url = url::Url::parse("https://auth.openai.com/api/accounts/authorize").unwrap();
        let mut q = url.query_pairs_mut();
        if let Some(reg) = &self.registration {
            q.append_pair("client_id", &reg.client_id);
        } else {
            q.append_pair("client_id", REGISTER)
                .append_pair("agent_name_hint", "Sonjoo");
        }
        q.append_pair("ext_agent_host_id", host)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect)
            .append_pair(
                "scope",
                "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
            )
            .append_pair("resource", RESOURCE)
            .append_pair("state", &self.state)
            .append_pair("nonce", &self.nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair(
                "code_challenge",
                &B64.encode(Sha256::digest(self.verifier.as_bytes())),
            );
        drop(q);
        url
    }
}

pub(super) fn start(app: &App, session: &mut Session, input: &Value) -> Result<Value> {
    session.pending = None;
    ensure!(input.get("apiKey").is_none(), BAD_TOKEN);
    if let Some(value) = input.get("accessToken") {
        let token = value.as_str().context(BAD_TOKEN)?.trim();
        ensure!(
            token.len() <= 16384
                && token.split('.').count() == 3
                && token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            BAD_TOKEN
        );
        let client = client(12)?;
        let keys = providers::response(client.get(format!("{ISSUER}/.well-known/jwks.json")))?;
        let claims = verified_claims(token, &keys, RESOURCE)
            .ok()
            .context(BAD_TOKEN)?;
        let tokens = Tokens::manual(token, &claims)?;
        session.connection = Some(connection(&client, tokens, None, "")?);
        return Ok(json!(session.connection));
    }
    let host = Host::load(app)?;
    let registration = match input.get("account").filter(|v| !v.is_null()) {
        Some(id) => Some(
            host.registrations
                .get(usize::try_from(id.as_u64().context(SIGN_IN)?)?)
                .context(SIGN_IN)?
                .clone(),
        ),
        None => None,
    };
    let pending = Pending::new(app.port, registration);
    let url = pending.authorize(&host.id);
    session.pending = Some(pending);
    Ok(json!({"authorizationUrl":url.as_str()}))
}

pub(in crate::server) async fn callback(app: App, query: String) -> Response {
    let outcome = tokio::task::spawn_blocking(move || finish(&app, &query)).await;
    let location = match outcome {
        Ok(Ok(true)) => "/settings?chatgpt=welcome#ai",
        Ok(Ok(false)) => "/settings#ai",
        _ => "/settings?chatgpt=failed#ai",
    };
    axum::response::Redirect::to(location).into_response()
}

fn finish(app: &App, query: &str) -> Result<bool> {
    let mut fields = BTreeMap::new();
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
        ensure!(fields.insert(name, value).is_none(), SIGN_IN);
    }
    let mut session = app.ai.try_lock().ok().context(SIGN_IN)?;
    let pending = session.pending.as_ref().context(SIGN_IN)?;
    ensure!(
        constant_token(fields.get("state").context(SIGN_IN)?, &pending.state),
        SIGN_IN
    );
    let pending = session.pending.take().context(SIGN_IN)?;
    ensure!(
        pending.started.elapsed() < Duration::from_secs(300)
            && !fields.contains_key("error")
            && fields.get("iss").is_none_or(|iss| iss == ISSUER),
        SIGN_IN
    );
    let returning = pending.registration.as_ref();
    let client_id = fields
        .get("client_id")
        .map(|v| v.as_ref())
        .or_else(|| returning.map(|r| r.client_id.as_str()))
        .context(SIGN_IN)?;
    ensure!(
        client_id != REGISTER
            && !client_id.is_empty()
            && client_id.len() <= 256
            && returning.is_none_or(|r| r.client_id == client_id),
        SIGN_IN
    );
    let client = client(12)?;
    let grant = exchange(
        &client,
        client_id,
        &[
            ("grant_type", "authorization_code"),
            (
                "code",
                fields
                    .get("code")
                    .filter(|v| !v.is_empty())
                    .context(SIGN_IN)?,
            ),
            ("code_verifier", &pending.verifier),
            ("redirect_uri", &pending.redirect),
        ],
    )?;
    let keys = providers::response(client.get(format!("{ISSUER}/.well-known/jwks.json")))?;
    let subject_hash = identity(
        grant["id_token"].as_str().context(SIGN_IN)?,
        &keys,
        client_id,
        &pending.nonce,
    )?;
    let tokens = Tokens::parse(&grant)?;
    let mut host = Host::load(app)?;
    let index = host
        .registrations
        .iter()
        .position(|r| r.client_id == client_id);
    let first = host.registrations.is_empty();
    let index = if let Some(index) = index {
        ensure!(
            host.registrations[index].subject_hash == subject_hash,
            SIGN_IN
        );
        index
    } else {
        ensure!(returning.is_none(), SIGN_IN);
        host.registrations.push(Registration {
            client_id: client_id.into(),
            subject_hash,
        });
        host.save(app)?;
        host.registrations.len() - 1
    };
    session.connection = Some(connection(&client, tokens, Some(index), client_id)?);
    Ok(first)
}

fn connection(
    client: &Client,
    tokens: Tokens,
    index: Option<usize>,
    client_id: &str,
) -> Result<Connection> {
    let catalog = providers::response(
        client
            .get(format!("{RESOURCE}/models"))
            .bearer_auth(&tokens.access),
    )?;
    let models = models(Provider::Chatgpt, &catalog)?;
    let labels = catalog["models"]
        .as_array()
        .context(SIGN_IN)?
        .iter()
        .filter(|m| m["visibility"] == "list")
        .filter_map(|m| {
            Some((
                m["slug"].as_str()?.to_owned(),
                m["display_name"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Ok(Connection {
        provider: Provider::Chatgpt,
        models,
        model: None,
        rate_per_million: 0,
        key: String::new(),
        connection_id: hex::encode(rand::random::<[u8; 16]>()),
        chatgpt: Some(Account {
            index,
            labels,
            client_id: client_id.into(),
            tokens,
        }),
    })
}

fn identity(jwt: &str, keys: &Value, client_id: &str, nonce: &str) -> Result<String> {
    let claims = verified_claims(jwt, keys, client_id)?;
    ensure!(
        claims["nonce"] == nonce && claims.get("azp").is_none_or(|id| id == client_id),
        SIGN_IN
    );
    let sub = claims["sub"].as_str().context(SIGN_IN)?;
    Ok(hex::encode(Sha256::digest(sub.as_bytes())))
}

fn verified_claims(jwt: &str, keys: &Value, audience: &str) -> Result<Value> {
    let (signed, sig) = jwt.rsplit_once('.').context(SIGN_IN)?;
    let (header, payload) = signed.split_once('.').context(SIGN_IN)?;
    let header: Value = serde_json::from_slice(&B64.decode(header)?)?;
    ensure!(
        header["alg"] == "RS256" && header["kid"].is_string(),
        SIGN_IN
    );
    let key = keys["keys"]
        .as_array()
        .context(SIGN_IN)?
        .iter()
        .find(|k| {
            k["kid"] == header["kid"]
                && k["kty"] == "RSA"
                && k["use"] == "sig"
                && k.get("alg").is_none_or(|a| a == "RS256")
        })
        .context(SIGN_IN)?;
    let public = signature::RsaPublicKeyComponents {
        n: B64.decode(key["n"].as_str().context(SIGN_IN)?)?,
        e: B64.decode(key["e"].as_str().context(SIGN_IN)?)?,
    };
    public
        .verify(
            &signature::RSA_PKCS1_2048_8192_SHA256,
            signed.as_bytes(),
            &B64.decode(sig)?,
        )
        .ok()
        .context(SIGN_IN)?;
    let claims: Value = serde_json::from_slice(&B64.decode(payload)?)?;
    let aud = &claims["aud"];
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    ensure!(
        claims["iss"] == ISSUER
            && claims["sub"].as_str().is_some_and(|s| !s.is_empty())
            && (aud == audience
                || aud
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|id| id == audience)))
            && claims["exp"].as_u64().is_some_and(|exp| exp > now)
            && claims
                .get("nbf")
                .is_none_or(|v| v.as_u64().is_some_and(|t| t <= now)),
        SIGN_IN
    );
    Ok(claims)
}

fn form(
    client: &Client,
    path: &str,
    client_id: &str,
    fields: &[(&str, &str)],
) -> reqwest::blocking::RequestBuilder {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client_id)
        .extend_pairs(fields.iter().copied())
        .finish();
    client
        .post(format!("{ISSUER}/api/accounts/oauth/{path}"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
}

fn exchange(client: &Client, id: &str, fields: &[(&str, &str)]) -> Result<Value> {
    let mut fields = fields.to_vec();
    fields.push(("resource", RESOURCE));
    providers::response(form(client, "token", id, &fields)).context(SIGN_IN)
}

struct Tokens {
    access: String,
    refresh: Option<String>,
    expires: Instant,
}

fn plan_scopes(scopes: &str) -> bool {
    ["resource.invoke", "chatgpt.tokens.use.direct"]
        .iter()
        .all(|required| {
            scopes
                .split_ascii_whitespace()
                .any(|scope| scope == *required)
        })
}

impl Tokens {
    // A pasted access token is short-lived. Sonjoo never imports a refresh token.
    fn manual(access: &str, claims: &Value) -> Result<Self> {
        ensure!(
            claims["scope"].as_str().is_some_and(plan_scopes)
                && claims["client_id"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty() && id != REGISTER),
            BAD_TOKEN
        );
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let remaining = Duration::from_secs(claims["exp"].as_u64().context(BAD_TOKEN)?)
            .checked_sub(now)
            .context(BAD_TOKEN)?;
        Ok(Self {
            access: access.into(),
            refresh: None,
            expires: Instant::now().checked_add(remaining).context(BAD_TOKEN)?,
        })
    }

    fn parse(grant: &Value) -> Result<Self> {
        let scopes = grant["scope"].as_str().context(SIGN_IN)?;
        ensure!(
            plan_scopes(scopes)
                && grant["token_type"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Bearer")),
            SIGN_IN
        );
        let token = |field: &str| {
            grant[field]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .context(SIGN_IN)
        };
        let seconds = grant["expires_in"]
            .as_u64()
            .filter(|v| *v > 0)
            .context(SIGN_IN)?;
        Ok(Self {
            access: token("access_token")?,
            refresh: Some(token("refresh_token")?),
            expires: Instant::now()
                .checked_add(Duration::from_secs(seconds))
                .context(SIGN_IN)?,
        })
    }
}

#[derive(Serialize)]
pub(super) struct Account {
    index: Option<usize>,
    labels: BTreeMap<String, String>,
    #[serde(skip)]
    client_id: String,
    #[serde(skip)]
    tokens: Tokens,
}

impl Account {
    pub(super) fn access_token(&mut self, client: &Client) -> Result<String> {
        let Some(refresh) = &self.tokens.refresh else {
            ensure!(self.tokens.expires > Instant::now(), BAD_TOKEN);
            return Ok(self.tokens.access.clone());
        };
        if self.tokens.expires <= Instant::now() + Duration::from_secs(30) {
            let grant = exchange(
                client,
                &self.client_id,
                &[("grant_type", "refresh_token"), ("refresh_token", refresh)],
            )?;
            self.tokens = Tokens::parse(&grant)?;
        }
        Ok(self.tokens.access.clone())
    }

    pub(super) fn revoke(self) -> Result<()> {
        let Some(refresh) = &self.tokens.refresh else {
            return Ok(());
        };
        let client = client(5)?;
        let request = || {
            form(
                &client,
                "revoke",
                &self.client_id,
                &[("token", refresh), ("token_type_hint", "refresh_token")],
            )
        };
        for attempt in 0..2 {
            match request().send() {
                Ok(r) if r.status() == 200 => return Ok(()),
                Ok(r) if !r.status().is_server_error() => break,
                _ if attempt == 0 => std::thread::sleep(Duration::from_millis(300)),
                _ => break,
            }
        }
        bail!("Disconnected locally. Check app access in ChatGPT settings.")
    }
}

pub(super) fn review(
    client: &Client,
    token: &str,
    model: &str,
    system: &str,
    text: &str,
) -> Result<Value> {
    let bytes = providers::response_bytes(
        client
            .post(format!("{RESOURCE}/responses"))
            .bearer_auth(token)
            .json(
                &json!({"model":model,"store":false,"stream":true,"instructions":system,
            "input":[{"role":"user","content":text}]}),
            ),
    )?;
    completed(
        std::str::from_utf8(&bytes)
            .ok()
            .context("Incomplete response.")?,
    )
}

fn completed(stream: &str) -> Result<Value> {
    let mut text = String::new();
    for data in stream.lines().filter_map(|l| l.strip_prefix("data:")) {
        let event: Value = serde_json::from_str(data)
            .ok()
            .context("Incomplete response.")?;
        match event["type"].as_str() {
            Some("response.output_text.delta") => {
                text.push_str(event["delta"].as_str().context("Incomplete response.")?)
            }
            Some("response.completed") if event["response"]["status"] == "completed" => {
                ensure!(!text.is_empty(), "Incomplete response.");
                return Ok(json!({"status":"completed","text":text}));
            }
            Some("response.incomplete") => return Ok(json!({"status":"incomplete"})),
            Some("response.failed" | "error") => {
                bail!("ChatGPT could not complete the review. Check your plan usage and access.")
            }
            _ => {}
        }
    }
    bail!("Incomplete response.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_uses_loopback_pkce_and_reuses_the_issued_client() {
        let first = Pending::new(7360, None);
        let params = |p: &Pending| {
            p.authorize("same-host")
                .query_pairs()
                .into_owned()
                .collect::<BTreeMap<_, _>>()
        };
        let query = params(&first);
        assert_eq!(query["client_id"], REGISTER);
        assert_eq!(query["agent_name_hint"], "Sonjoo");
        assert_eq!(
            query["redirect_uri"],
            format!("http://127.0.0.1:7360{CALLBACK}")
        );
        assert_eq!(
            query["code_challenge"],
            B64.encode(Sha256::digest(first.verifier.as_bytes()))
        );
        assert!(!query.contains_key("code_verifier"));
        let next = params(&Pending::new(
            7361,
            Some(Registration {
                client_id: "issued".into(),
                subject_hash: "hash".into(),
            }),
        ));
        assert_eq!(next["client_id"], "issued");
        assert!(!next.contains_key("agent_name_hint"));
        assert_eq!(query["ext_agent_host_id"], next["ext_agent_host_id"]);
        for name in ["state", "nonce", "code_challenge"] {
            assert_ne!(query[name], next[name]);
        }
    }

    #[test]
    fn verifies_the_signed_identity_for_this_attempt_and_requires_plan_permission() {
        // A signed test identity (issuer, client, nonce, user, expiry 2100). No private key.
        let keys = json!({"keys":[{"kid":"test","kty":"RSA","use":"sig","alg":"RS256",
            "n":"34ufqRQZLzOpaXX0MZM6Z6Ir-n-jl0zTqhhYk3wE3NMx-9Em0tJW6H_1o9P2DS7aARJ5rCrnGPZBe3oj3c5CcfkrM6wjtwcJzGE5DZSts7JS0WkNeGAlFGVtiIC9kF_vg14pSPVwYQz-ysw419b2ZJKqLtdrpJC9OE1ckWUqOzf8OXMi8FVJSrXgrkeQsS1ruP-wJAtYwy-TfYYqgLEsPNVk5DTh3pMTn8bgjRsHw7YaXjbjOdC-RR5BGL_DfpnJAKMmxZudzS31P5ScXhifFp6posPsHH3vwzI34BBL8UOK02DTWX6uHCa1uiVnJWuA5BhLzpcy8MyeABYkiDu20Q","e":"AQAB"}]});
        let signed = "eyJhbGciOiJSUzI1NiIsImtpZCI6InRlc3QifQ.eyJpc3MiOiJodHRwczovL2F1dGgub3BlbmFpLmNvbSIsImF1ZCI6ImNsaWVudCIsIm5vbmNlIjoibm9uY2UiLCJzdWIiOiJ1c2VyIiwiZXhwIjo0MTAyNDQ0ODAwfQ";
        let token = format!(
            "{signed}.wNLdAVWVUvdZEXPCGczrz0Yo3N2286Uq6lqTv2wIY9g_r0PoLLRoJKobAz1QO_JIoaJ1EtYNP5xN7SYhK2Za-bhdfA6oRi3_p6Na_Wv_qe-K7gGKU9oi9KPZmrYPsrgF6aWSQp58YE9GQ7nEbjT-4SEQqQiMohr5bVWlWbwRVHAwBl8dBhGZkxf0uAdotdXFmlqHQDzWhAkW-mnMDA3-QGa4fi6YxiFKbpGdo4K0an2RSsK91Y3PbctqFyuRycYxXD1wstn039ETFM0XQDq6Yerl-BdSHIW3P1j-ORsVhAUXCGdyjIJsDKa_MnLpneVxPTcHI3nRYXGAO-E23fUnEg"
        );
        assert!(identity(&token, &keys, "client", "nonce").is_ok());
        assert!(identity(&token, &keys, "wrong", "nonce").is_err());
        assert!(identity(&token, &keys, "client", "wrong").is_err());
        assert!(identity(&format!("{signed}.AAAA"), &keys, "client", "nonce").is_err());
        let mut grant = json!({"access_token":"access-secret","refresh_token":"refresh-secret","expires_in":3600,
            "token_type":"Bearer","scope":"openid resource.invoke"});
        assert!(Tokens::parse(&grant).is_err());
        grant["scope"] = json!("resource.invoke chatgpt.tokens.use.direct");
        let account = Account {
            index: Some(0),
            labels: BTreeMap::new(),
            client_id: "issued".into(),
            tokens: Tokens::parse(&grant).unwrap(),
        };
        assert_eq!(json!(account), json!({"index":0,"labels":{}}));
    }

    #[test]
    fn manual_plan_tokens_expire_without_refresh_and_never_serialize() {
        let mut claims = json!({"client_id":"test","scope":"resource.invoke chatgpt.tokens.use.direct","exp":4102444800u64});
        let mut account = Account {
            index: None,
            labels: BTreeMap::new(),
            client_id: String::new(),
            tokens: Tokens::manual("private-access-token", &claims).unwrap(),
        };
        assert_eq!(json!(account), json!({"index":null,"labels":{}}));
        let client = client(1).unwrap();
        assert_eq!(
            account.access_token(&client).unwrap(),
            "private-access-token"
        );
        account.tokens.expires = Instant::now();
        assert!(account.access_token(&client).is_err());
        account.revoke().unwrap();
        claims["scope"] = json!("resource.invoke");
        assert!(Tokens::manual("token", &claims).is_err());
        claims["scope"] = json!("resource.invoke chatgpt.tokens.use.direct");
        claims["exp"] = json!(1);
        assert!(Tokens::manual("token", &claims).is_err());
    }

    #[test]
    fn ignores_partial_text_and_stops_on_stream_failure() {
        let part = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"{}\"}\n\n";
        assert!(completed(part).is_err());
        assert!(completed(&format!("{part}data: {{\"type\":\"response.failed\"}}")).is_err());
        let result=completed(&format!("{part}data: {{\"type\":\"response.completed\",\"response\":{{\"status\":\"completed\"}}}}")).unwrap();
        assert_eq!(completion(Provider::Chatgpt, &result), ("{}", false));
    }
}
