use crate::types::{DepTier, DetectedDep, FileKind, ScannedFile};
use std::collections::BTreeMap;

struct DepRule {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    tier: DepTier,
    optional: bool,
    needles: &'static [&'static str],
}

const DEP_RULES: &[DepRule] = &[
    // Tier 1: Light mocks (+3 cr)
    DepRule {
        id: "postgres",
        name: "PostgreSQL Database",
        category: "Database",
        tier: DepTier::Light,
        optional: false,
        needles: &[
            "postgres",
            "tokio-postgres",
            "sqlx",
            "psycopg",
            "pgx",
            "drizzle-orm/pg",
            "prisma",
            "typeorm",
            "postgres_url",
            "database_url",
        ],
    },
    DepRule {
        id: "mysql",
        name: "MySQL / MariaDB",
        category: "Database",
        tier: DepTier::Light,
        optional: false,
        needles: &["mysql2", "pymysql", "go-sql-driver/mysql", "mariadb", "mysql_url"],
    },
    DepRule {
        id: "redis",
        name: "Redis / Valkey Cache",
        category: "Cache",
        tier: DepTier::Light,
        optional: true,
        needles: &["ioredis", "redis_url", "deadpool-redis", "\"redis\"", "redis-py", "valkey"],
    },
    DepRule {
        id: "mongodb",
        name: "MongoDB",
        category: "Database",
        tier: DepTier::Light,
        optional: false,
        needles: &["mongoose", "pymongo", "mongodb", "mongo_uri"],
    },
    DepRule {
        id: "s3",
        name: "S3 / R2 / MinIO Object Storage",
        category: "Storage",
        tier: DepTier::Light,
        optional: true,
        needles: &["@aws-sdk/client-s3", "aws-sdk-s3", "boto3", "minio", "s3_bucket", "r2_bucket"],
    },
    DepRule {
        id: "smtp",
        name: "SMTP / Transactional Email",
        category: "Messaging",
        tier: DepTier::Light,
        optional: true,
        needles: &["nodemailer", "lettre", "resend", "postmark", "smtp_host", "mailgun"],
    },
    // Tier 2: Medium mocks (+8 cr)
    DepRule {
        id: "stripe",
        name: "Stripe / Card Billing API",
        category: "Payments",
        tier: DepTier::Medium,
        optional: true,
        needles: &["stripe_secret", "stripe_webhook", "\"stripe\"", "async-stripe", "stripe-go"],
    },
    DepRule {
        id: "oauth_idp",
        name: "External OAuth / Auth0 / Clerk / Firebase",
        category: "Auth",
        tier: DepTier::Medium,
        optional: true,
        needles: &[
            "auth0",
            "@clerk/",
            "firebase-admin",
            "supabase",
            "okta",
            "google_client_secret",
            "cognito",
        ],
    },
    DepRule {
        id: "message_broker",
        name: "Kafka / RabbitMQ / NATS Broker",
        category: "Queue",
        tier: DepTier::Medium,
        optional: false,
        needles: &["kafkajs", "rdkafka", "amqplib", "lapin", "rabbitmq", "async-nats", "celery"],
    },
    DepRule {
        id: "search_engine",
        name: "Elasticsearch / OpenSearch / Meilisearch",
        category: "Search",
        tier: DepTier::Medium,
        optional: true,
        needles: &["@elastic/elasticsearch", "opensearch", "meilisearch", "algoliasearch"],
    },
    DepRule {
        id: "twilio",
        name: "Twilio / SendGrid / SMS API",
        category: "Messaging",
        tier: DepTier::Medium,
        optional: true,
        needles: &["twilio", "@sendgrid/", "sendgrid_api_key", "vonage"],
    },
    DepRule {
        id: "llm_api",
        name: "External LLM APIs (OpenAI / Anthropic / Gemini)",
        category: "AI",
        tier: DepTier::Medium,
        optional: true,
        needles: &[
            "openai_api_key",
            "anthropic_api_key",
            "\"openai\"",
            "@anthropic-ai/sdk",
            "langchain",
            "gemini_api_key",
        ],
    },
    // Tier 3: Heavy mocks (+20 cr)
    DepRule {
        id: "crypto_exchange",
        name: "Crypto Exchange APIs (Binance / Bybit / Coinbase / CCXT)",
        category: "Crypto Exchange",
        tier: DepTier::Heavy,
        optional: false,
        needles: &[
            "ccxt",
            "binance",
            "bybit",
            "coinbase",
            "okx",
            "kraken",
            "hyperliquid",
            "deribit",
        ],
    },
    DepRule {
        id: "evm_rpc",
        name: "Ethereum / EVM Multi-Node RPC",
        category: "Blockchain RPC",
        tier: DepTier::Heavy,
        optional: false,
        needles: &["ethers", "viem", "web3", "alloy", "wagmi", "alchemy_api_key", "infura_"],
    },
    DepRule {
        id: "solana_btc_rpc",
        name: "Solana / Bitcoin / Cosmos Node RPC",
        category: "Blockchain RPC",
        tier: DepTier::Heavy,
        optional: false,
        needles: &[
            "@solana/web3.js",
            "solana-client",
            "anchor-lang",
            "bitcoincore-rpc",
            "helius",
            "cosmrs",
        ],
    },
    DepRule {
        id: "grpc_mesh",
        name: "External gRPC / Protobuf Service Mesh",
        category: "Microservices",
        tier: DepTier::Heavy,
        optional: true,
        needles: &["@grpc/grpc-js", "tonic", "google.golang.org/grpc", "grpcio"],
    },
];

pub fn detect_external_deps(files: &[ScannedFile]) -> Vec<DetectedDep> {
    let mut hits: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();

    for file in files {
        let is_config_or_deploy = matches!(
            file.kind,
            FileKind::Config | FileKind::Deploy | FileKind::Spec | FileKind::Prod
        );
        if !is_config_or_deploy {
            continue;
        }
        let lower_content = file.content.to_ascii_lowercase();
        for rule in DEP_RULES {
            let entry = hits.entry(rule.id).or_default();
            if entry.len() >= 3 {
                continue;
            }
            for needle in rule.needles {
                if let Some(pos) = lower_content.find(needle) {
                    let line_no = lower_content[..pos].bytes().filter(|&b| b == b'\n').count() + 1;
                    let note = format!("{}:{} ({})", file.rel_path, line_no, needle.trim_matches('"'));
                    if !entry.contains(&note) {
                        entry.push(note);
                    }
                    break;
                }
            }
        }
    }

    let mut deps: Vec<DetectedDep> = DEP_RULES
        .iter()
        .filter_map(|rule| {
            let evidence = hits.remove(rule.id).unwrap_or_default();
            if evidence.is_empty() {
                return None;
            }
            Some(DetectedDep {
                id: rule.id.to_owned(),
                name: rule.name.to_owned(),
                category: rule.category.to_owned(),
                tier: rule.tier,
                mock_credits: rule.tier.mock_credits(),
                evidence,
                optional: rule.optional,
            })
        })
        .collect();

    deps.sort_by(|a, b| b.tier.cmp(&a.tier).then_with(|| a.name.cmp(&b.name)));
    deps
}
