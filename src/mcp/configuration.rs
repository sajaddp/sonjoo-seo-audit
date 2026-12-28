//! All agent settings go through the same site profile and audit validators.
use super::*;
use crate::{profiles, schedule};
use anyhow::{Context, ensure};

fn object(fields: Value) -> Value {
    json!({"type":"object","properties":fields,"additionalProperties":false})
}

pub(super) fn schemas(tools: &mut [Value]) {
    let flag = json!({"type":"boolean"});
    let text = json!({"type":"string"});
    let strings = json!({"type":"array","items":text});
    let id = json!({"type":"integer","minimum":1});
    let range = |min: u64, max: u64| json!({"type":"integer","minimum":min,"maximum":max});
    let mut run = tools.iter().find(|t| t["name"] == "audit_url").unwrap()["inputSchema"].clone();
    let props = &mut run["properties"];
    let options = object(json!({
        "crawl":flag,"discoverSitemaps":flag,"measureCwv":flag,"mobile":flag,
        "mobileBudget":{"oneOf":[range(1,u32::MAX.into()),{"const":"all"}],"description":"With mobile enabled, attempt up to N pages (default 25) or all eligible pages."},
        "simulateInteraction":flag,"refresh":flag,"save":flag,"ignoreCrawlDelay":flag,
        "concurrency":range(1,20),"timeout":range(1000,120000),"maxDuration":range(10,3600),
        "maxPages":props["maxPages"],"maxDepth":props["maxDepth"],"categories":strings,
        "urlList":{"type":"string","description":"Plain text, 1 to 1000 URLs on this origin."}
    }));
    let rendering = object(
        json!({"timeout_ms":range(1000,300000),"ready_selector":text,
        "settle_ms":range(0,5000),"block_resources":strings,"authorize_interactions":flag,
        "interactions":{"type":"array","items":{"type":"object"}}}),
    );
    let crawler = object(
        json!({"include":strings,"exclude":strings,"comparison_agents":strings,"check_slash_variants":flag,"exclude_link_selectors":strings,"allow_query_params":strings,
        "drop_query_prefixes":strings,"delay_ms":range(0,60000),"per_host_delay_ms":range(0,60000),
        "per_host_concurrency":range(1,5),"max_retry_after_ms":range(0,600000),
        "max_depth":props["maxDepth"],"record_text":flag,"user_agent":text,"network_profile":text,
        "rendering":rendering,"compare_crawler_responses":flag,
        "robots_simulation":object(json!({"origin":text,"text":text,"authorized":flag}))}),
    );
    let extract = object(
        json!({"name":text,"selector":text,"attribute":text,"multiple":flag,
        "method":text,"source":text,"output":text,"expression":text,"group":{"type":"integer"},"max_matches":id}),
    );
    let mut settings = object(json!({
        "crawler":crawler,
        "rules":object(json!({"enable":strings,"disable":strings,"override":{"type":"object"}})),
        "rule_options":{"type":"object","description":"Rule IDs mapped to their supported option tables."},
        "custom":object(json!({"extract":{"type":"array","maxItems":crate::custom::MAX_EXTRACTION_RULES,"items":extract},
            "search":{"type":"array","items":{"type":"object"}}})),
        "external_links":object(json!({"enabled":flag,"timeout_ms":range(1000,60000),"cache_ttl_days":range(0,365),"concurrency":range(1,20)})),
        "ci":object(json!({"fail_under":range(0,100),"min_coverage":range(0,100)}))
    }));
    props["profileId"] = id.clone();
    props["useSiteProfile"] = json!({"type":"boolean","description":"Opt into the site's default profile when no ID is supplied."});
    props["config"] = settings.clone();
    props["options"] = options.clone();
    props["question"] =
        json!({"type":"string","description":"Optional audit question, 1 to 500 characters."});
    // Search rules are temporary. Persistent network references are configured locally.
    settings["properties"]["custom"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("search");
    settings["properties"]["crawler"]["properties"]
        .as_object_mut()
        .unwrap()
        .remove("network_profile");
    for tool in tools {
        let name = tool["name"].as_str().unwrap().to_owned();
        let schema = &mut tool["inputSchema"];
        match name.as_str() {
            "audit_url" => *schema = run.clone(),
            "audit_config" => {
                *schema = run.clone();
                schema["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("resumeRunId");
            }
            "manage_profile" => {
                schema["properties"] = json!({"url":text,"action":{"type":"string","enum":["create","update","delete"]},
                    "confirm":flag,"id":id,"name":text,"isDefault":flag,"config":settings,"options":options});
                schema["required"] = json!(["url", "action", "confirm"]);
            }
            "manage_schedule" => {
                schema["properties"] = json!({"url":text,"action":{"type":"string","enum":["create","update"]},
                    "confirm":flag,"id":id,"auditId":text,"enabled":flag,"intervalHours":{"type":"integer","enum":[24,168]},
                    "profileMode":{"type":"string","enum":["default","named","frozen"]},"profileId":id});
                schema["required"] = json!(["url", "action", "confirm"]);
            }
            _ => {}
        }
    }
}

pub(super) struct Plan {
    pub config: Value,
    pub config_path: Option<PathBuf>,
    pub opts: AuditOptions,
    pub warnings: Vec<String>,
    pub profile: Option<Value>,
}

pub(super) fn error(err: anyhow::Error) -> Value {
    fail(
        if err.to_string().starts_with("Invalid configuration") {
            "config"
        } else {
            "usage"
        },
        err.to_string().chars().take(512).collect::<String>(),
        None,
    )
}

impl Service {
    pub(super) fn plan(&self, args: &Value) -> Result<Plan> {
        let url = crate::context::validate_url(string(args, "url"))?;
        let loaded = config::load_config(
            &std::env::current_dir()?,
            &json!({}),
            self.options.config.as_deref(),
        )
        .context("Unable to load the server's audit configuration.")?;
        let profile_id = args["profileId"].as_i64();
        ensure!(
            args.get("profileId").is_none()
                || (profile_id.is_some() && args["useSiteProfile"] != false),
            "Choose one site profile."
        );
        let profile = if profile_id.is_some() || args["useSiteProfile"] == true {
            Some(
                profiles::select(&self.store.connection()?, url.as_str(), profile_id)?
                    .context("Profile unavailable for this origin.")?,
            )
        } else {
            None
        };
        let empty = json!({});
        let mut saved = profile
            .as_ref()
            .map_or_else(|| empty.clone(), |p| p.config.clone());
        let mut options = profile
            .as_ref()
            .map_or_else(|| empty.clone(), |p| p.options.clone());
        if let Some(depth) = options.get("maxDepth") {
            saved["crawler"]["max_depth"] = depth.clone();
        }
        if let Some(overrides) = args.get("options") {
            options = config::merge_configs(&options, overrides);
        }
        let mut patch = args.get("config").unwrap_or(&empty).clone();
        if let Some(depth) = args
            .get("maxDepth")
            .or_else(|| args.pointer("/options/maxDepth"))
        {
            patch["crawler"]["max_depth"] = depth.clone();
        }
        for (src, dst) in [
            ("render", "measureCwv"),
            ("categories", "categories"),
            ("save", "save"),
            ("crawl", "crawl"),
            ("discoverSitemaps", "discoverSitemaps"),
            ("maxPages", "maxPages"),
        ] {
            if let Some(value) = args.get(src) {
                options[dst] = value.clone();
            }
        }
        if let Some(respect) = args["respectCrawlDelay"].as_bool() {
            options["ignoreCrawlDelay"] = json!(!respect);
        }
        if options.get("urlList").is_some() {
            ensure!(
                options["crawl"] != false
                    && args.get("maxPages").is_none()
                    && args.pointer("/options/maxPages").is_none(),
                "URL lists require crawling and set their own page budget."
            );
        }
        let categories = serde_json::from_value::<Vec<String>>(
            options.get("categories").cloned().unwrap_or(json!([])),
        )?;
        let mut config = profiles::merge_config(&loaded.config, &saved, &patch, &categories)?;
        let mut warnings = config::assert_runnable_config(&config, None, &categories)?;
        let mut base = AuditOptions::from_config(url.to_string(), &config)?;
        base.measure_cwv &= self.options.allow_private;
        let (pages, duration) = audit_limits(args, &config)?;
        base.max_pages = pages;
        let mut opts = profiles::apply_options(&base, &options)?;
        opts.question = args["question"].as_str().map(str::to_owned);
        opts.sitemap_only = args["sitemapOnly"] == true;
        ensure!(
            !opts.sitemap_only || config["crawler"]["max_depth"].is_null(),
            "sitemapOnly does not support a linked depth limit."
        );
        if !opts.crawl && args.get("maxDurationS").is_some() {
            warnings.push("maxDurationS applies to crawl collection only.".into());
        }
        opts.max_duration = opts.crawl.then_some(if args.get("maxDurationS").is_some() {
            duration
        } else {
            opts.max_duration.unwrap_or(duration)
        });
        opts.validate()?;
        config["output"]["save"] = json!(opts.save);
        if let Some(reference) = config["crawler"]["network_profile"].as_str() {
            crate::network_profile::NetworkProfile::load(reference, &url, true)
                .context("Network profile unavailable for this origin or caller.")?;
        }
        if let Some(sim) = crate::crawler::robots_store::Simulation::configured(&config["crawler"])?
        {
            ensure!(
                opts.crawl
                    && !opts.staging
                    && !opts.sitemap_only
                    && opts.seed_urls.is_empty()
                    && sim.origin == url.origin().ascii_serialization(),
                "Robots simulation requires a linked crawl on the authorized origin."
            );
        }
        let profile = profile.map(|p| p.provenance());
        Ok(Plan {
            config,
            config_path: loaded.config_path,
            opts,
            warnings,
            profile,
        })
    }

    pub(super) fn preview(&self, plan: &Plan) -> Result<Value> {
        let origin = profiles::origin(&plan.opts.url)?;
        let conn = self.store.connection()?;
        let mut query = conn.prepare(
            "SELECT id,name,is_default FROM crawl_profiles WHERE origin=?1 ORDER BY id LIMIT 51",
        )?;
        let mut profiles = query.query_map([&origin], |r| {
            Ok(json!({"id":r.get::<_,i64>(0)?, "name":r.get::<_,String>(1)?, "isDefault":r.get::<_,bool>(2)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        let schedule = conn.query_row(
            "SELECT id,enabled,interval_hours,minutes FROM crawl_schedules LEFT JOIN schedule_monitors ON schedule_id=id WHERE origin=?1",
            [&origin],|r| {
                Ok(json!({"id":r.get::<_,i64>(0)?, "enabled":r.get::<_,bool>(1)?, "intervalHours":r.get::<_,i64>(2)?, "monitorMinutes":r.get::<_,Option<i64>>(3)?}))
            }).optional()?;
        let schema = &tool_descriptors()
            .iter()
            .find(|t| t["name"] == "audit_config")
            .unwrap()["inputSchema"]["properties"]["config"]["properties"];
        let mut settings = json!({});
        for (section, fields) in schema.as_object().unwrap() {
            if let Some(value) = plan.config.get(section) {
                settings[section] = value.clone();
                if section == "rule_options"
                    && let Some(entries) = settings[section].as_object_mut()
                {
                    entries.retain(|rule, _| engine::rule_definition(rule).is_some());
                }
                if let Some(keys) = fields["properties"].as_object() {
                    settings[section]
                        .as_object_mut()
                        .context("Expected a settings table.")?
                        .retain(|key, _| keys.contains_key(key));
                }
            }
        }
        let mut options = serde_json::to_value(&plan.opts)?;
        options["seedCount"] = json!(plan.opts.seed_urls.len());
        options.as_object_mut().unwrap().remove("seedUrls");
        options.as_object_mut().unwrap().remove("url");
        options["ignoreCrawlDelay"] = json!(
            plan.opts.ignore_crawl_delay
                || plan.opts.staging
                || plan.config["crawler"]["respect_crawl_delay"] == false
        );
        options["respectRobots"] =
            json!(!plan.opts.staging && plan.config["crawler"]["respect_robots"] != false);
        if plan.opts.crawl && plan.opts.discover_sitemaps.is_none() {
            options["discoverSitemaps"] =
                json!(plan.config["crawler"]["discover_sitemaps"] != false);
        }
        let more = profiles.len() > 50;
        profiles.truncate(50);
        let result = json!({"origin":origin,"valid":true,"precedence":["defaults","global","TOML","project settings","selected profile","run config","run options","top-level arguments"],
            "profile":plan.profile,"profiles":profiles,"moreProfiles":more,"schedule":schedule,
            "config":settings,"options":options,"warnings":plan.warnings,"maxConfigBytes":profiles::MAX_CONFIG_BYTES});
        let text = serde_json::to_string(&result)?;
        ensure!(
            text.len() <= 65536,
            "Preview exceeds 64 KiB. Reduce the settings or extraction list."
        );
        Ok(ok_with_text(result, text))
    }

    pub(super) fn manage(&self, name: &str, args: &Value) -> Result<Value> {
        let origin = profiles::origin(string(args, "url"))?;
        let action = string(args, "action");
        let permission = if name == "manage_schedule" {
            "schedule"
        } else if action == "delete" {
            "delete"
        } else {
            "profile"
        };
        ensure!(
            args["confirm"] == true
                && self
                    .options
                    .allow_write
                    .contains(&format!("{permission}={origin}")),
            "Explicit confirmation and an operator grant for this action and origin are required."
        );
        let mut fields = args.as_object().unwrap().clone();
        for key in ["confirm", "action", "id"] {
            fields.remove(key);
        }
        let id = args["id"].as_i64();
        ensure!(
            (action == "create" && args.get("id").is_none())
                || (action != "create" && id.is_some()),
            "Pass id only for update or delete."
        );
        if name == "manage_profile" {
            if action == "delete" {
                ensure!(fields.len() == 1, "Delete accepts only the target profile.");
                let deleted = self.store.connection()?.execute(
                    "DELETE FROM crawl_profiles WHERE id=?1 AND origin=?2",
                    rusqlite::params![id, origin],
                )?;
                ensure!(deleted == 1, "Profile unavailable for this origin.");
                return Ok(ok(json!({"deleted":id})));
            }
            ensure!(
                args.pointer("/config/crawler/network_profile").is_none(),
                "Configure persistent network access locally."
            );
            let input = serde_json::from_value(Value::Object(fields))?;
            let profile = match id {
                Some(id) => profiles::update(&self.store, id, input)?
                    .context("Profile unavailable for this origin.")?,
                None => profiles::create(&self.store, input)?,
            };
            return Ok(ok(profile.provenance()));
        }
        fields.remove("url");
        let now = schedule::now();
        match id {
            None => {
                let request = serde_json::from_value(Value::Object(fields))?;
                ensure!(
                    matches!(
                        schedule::create_scoped(&self.store, request, now, Some(&origin))?,
                        schedule::CreateOutcome::Created
                    ),
                    "Choose a completed, same-origin audit and available profile without an existing schedule."
                );
            }
            Some(id) => {
                ensure!(!fields.is_empty(), "Choose a schedule change.");
                let request = serde_json::from_value(Value::Object(fields))?;
                ensure!(
                    matches!(
                        schedule::update_scoped(&self.store, id, request, now, Some(&origin))?,
                        schedule::UpdateOutcome::Updated
                    ),
                    "Schedule or profile unavailable for this origin."
                );
            }
        }
        Ok(ok(json!({"origin":origin,"action":action,"applied":true})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_and_execution_share_temporary_settings_and_scoped_writes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::at(dir.path().join("test.db"))?;
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "[crawler]\nmax_pages=9\n[output]\npath='hidden-path'\n",
        )?;
        let mut service = Service::new(
            Options {
                config: Some(path),
                ..Default::default()
            },
            store,
        )?;
        let url = "https://example.org/shop";
        let create = json!({"url":url,"name":"Shop","isDefault":true,"confirm":true,"action":"create",
            "options":{"crawl":true,"maxPages":7,"maxDepth":2},
            "config":{"crawler":{"include":["/shop/*"]},"custom":{"extract":[{"name":"Title","selector":"h1"}]}}});
        validate_args("manage_profile", &create)?;
        assert!(service.manage("manage_profile", &create).is_err());
        service
            .options
            .allow_write
            .push("profile=https://example.org".into());
        let id = service.manage("manage_profile", &create)?["structuredContent"]["id"].clone();
        let args = json!({"url":url,"profileId":id,"maxPages":4,"maxDepth":0,"render":false,
          "config":{"crawler":{"delay_ms":200},"rules":{"disable":["core-title-present"]}}});
        for tool in ["audit_config", "audit_url"] {
            validate_args(tool, &args)?;
        }
        let temporary = json!({"url":url,"config":{"custom":{"search":[]}}});
        validate_args("audit_config", &temporary)?;
        service.plan(&temporary)?;
        assert!(
            validate_args(
                "manage_profile",
                &json!({"url":url,"confirm":true,"action":"create","config":temporary["config"]})
            )
            .is_err()
        );
        let plan = service.plan(&args)?;
        assert_eq!(plan.opts.max_pages, 4);
        assert!(plan.opts.crawl);
        let preview = service.call("audit_config", &args)?;
        assert!(!preview.to_string().contains("hidden-path"));
        let settings = &preview["structuredContent"]["config"];
        assert_eq!(settings["crawler"]["max_depth"], 0);
        assert_eq!(settings["custom"]["extract"][0]["method"], "css");
        assert_eq!(settings["crawler"]["include"][0], "/shop/*");
        assert_eq!(service.plan(&json!({"url":url}))?.opts.max_pages, 9);
        assert_eq!(
            service
                .plan(&json!({"url":url,"useSiteProfile":true}))?
                .opts
                .max_pages,
            7
        );
        assert!(
            service
                .plan(&json!({"url":"https://other.org","profileId":id}))
                .is_err()
        );
        let mut delete = json!({"url":url,"confirm":true,"action":"delete","id":id});
        assert!(service.manage("manage_profile", &delete).is_err());
        service
            .options
            .allow_write
            .push("delete=https://example.org".into());
        delete["confirm"] = json!(false);
        assert!(service.manage("manage_profile", &delete).is_err());
        delete["confirm"] = json!(true);
        service.manage("manage_profile", &delete)?;
        assert!(service.plan(&args).is_err());
        Ok(())
    }

    #[test]
    fn agent_settings_cannot_override_transport_or_pass_credentials() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let service = Service::new(Options::default(), Store::at(dir.path().join("test.db"))?)?;
        for patch in [
            json!({"_runtime":{"network":{"mode":"open"}}}),
            json!({"crawler":{"headers":{}}}),
            json!({"output":{"path":"/tmp/path"}}),
            json!({"crawler":{"per_host_concurrency":100}}),
        ] {
            let args = json!({"url":"https://example.org","config":patch});
            assert!(validate_args("audit_config", &args).is_err());
            assert!(service.plan(&args).is_err());
        }
        let response = service.call(
            "audit_config",
            &json!({"url":"https://hidden:secret@example.org"}),
        )?;
        assert_eq!(response["isError"], true);
        assert!(!response.to_string().contains("secret"));
        Ok(())
    }
}
