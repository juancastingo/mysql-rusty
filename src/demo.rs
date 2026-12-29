use crate::db::{
    CellValue, ColumnInfo, DatabaseSchema, ForeignKeyInfo, IndexInfo, QueryResult, TableSchema,
};
use anyhow::{Result, anyhow};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub type DemoUserList = Vec<(crate::db::UserInfo, Vec<String>)>;

#[derive(Clone)]
pub struct DemoStore {
    pub tables: Arc<Mutex<HashMap<String, QueryResult>>>,
    pub users: Arc<Mutex<DemoUserList>>,
}

impl Default for DemoStore {
    fn default() -> Self {
        let mut map = HashMap::new();
        map.insert("users".to_string(), demo_users_table());
        map.insert("products".to_string(), demo_products_table());
        map.insert("orders".to_string(), demo_orders_table());
        map.insert("order_items".to_string(), demo_order_items_table());
        map.insert("payments".to_string(), demo_payments_table());
        map.insert("events_daily".to_string(), demo_events_daily_table());
        map.insert(
            "pageviews_summary".to_string(),
            demo_pageviews_summary_table(),
        );
        map.insert("tables".to_string(), demo_tables_table());
        map.insert("columns".to_string(), demo_columns_table());
        let demo_users = vec![
            (
                crate::db::UserInfo {
                    user: "admin".to_string(),
                    host: "%".to_string(),
                    plugin: "caching_sha2_password".to_string(),
                    account_locked: false,
                    password_expired: false,
                },
                vec!["GRANT ALL PRIVILEGES ON *.* TO `admin`@`%` WITH GRANT OPTION".to_string()],
            ),
            (
                crate::db::UserInfo {
                    user: "app_user".to_string(),
                    host: "%".to_string(),
                    plugin: "caching_sha2_password".to_string(),
                    account_locked: false,
                    password_expired: false,
                },
                vec![
                    "GRANT SELECT, INSERT, UPDATE, DELETE ON `ecommerce_prod`.* TO `app_user`@`%`"
                        .to_string(),
                ],
            ),
            (
                crate::db::UserInfo {
                    user: "read_only".to_string(),
                    host: "localhost".to_string(),
                    plugin: "mysql_native_password".to_string(),
                    account_locked: false,
                    password_expired: false,
                },
                vec!["GRANT SELECT ON *.* TO `read_only`@`localhost`".to_string()],
            ),
        ];
        Self {
            tables: Arc::new(Mutex::new(map)),
            users: Arc::new(Mutex::new(demo_users)),
        }
    }
}

// ============================================================================
// Built-in Sandbox / Demo Engine (`ecommerce_prod` & `analytics_dw`)
// ============================================================================

pub fn build_demo_schema(database: &str) -> DatabaseSchema {
    if database == "analytics_dw" {
        return DatabaseSchema {
            name: "analytics_dw".to_string(),
            tables: vec![
                TableSchema {
                    name: "events_daily".to_string(),
                    table_type: "BASE TABLE".to_string(),
                    engine: "InnoDB".to_string(),
                    approx_rows: 14500,
                    columns: vec![
                        ColumnInfo {
                            name: "event_date".to_string(),
                            data_type: "date".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "channel".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "active_users".to_string(),
                            data_type: "int unsigned".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: Some("0".to_string()),
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "conversion_rate".to_string(),
                            data_type: "decimal(5,2)".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: Some("0.00".to_string()),
                            extra: String::new(),
                        },
                    ],
                    foreign_keys: vec![],
                    indexes: vec![],
                },
                TableSchema {
                    name: "pageviews_summary".to_string(),
                    table_type: "BASE TABLE".to_string(),
                    engine: "InnoDB".to_string(),
                    approx_rows: 82000,
                    columns: vec![
                        ColumnInfo {
                            name: "path".to_string(),
                            data_type: "varchar(255)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "views".to_string(),
                            data_type: "bigint unsigned".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: Some("0".to_string()),
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "avg_time_sec".to_string(),
                            data_type: "decimal(6,2)".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: Some("0.00".to_string()),
                            extra: String::new(),
                        },
                    ],
                    foreign_keys: vec![],
                    indexes: vec![],
                },
            ],
            ..Default::default()
        };
    }

    if database == "information_schema" {
        return DatabaseSchema {
            name: "information_schema".to_string(),
            tables: vec![
                TableSchema {
                    name: "TABLES".to_string(),
                    table_type: "SYSTEM VIEW".to_string(),
                    engine: "MEMORY".to_string(),
                    approx_rows: 120,
                    columns: vec![
                        ColumnInfo {
                            name: "TABLE_SCHEMA".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "TABLE_NAME".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "TABLE_TYPE".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "ENGINE".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: true,
                            is_primary_key: false,
                            default_value: None,
                            extra: String::new(),
                        },
                    ],
                    foreign_keys: vec![],
                    indexes: vec![],
                },
                TableSchema {
                    name: "COLUMNS".to_string(),
                    table_type: "SYSTEM VIEW".to_string(),
                    engine: "MEMORY".to_string(),
                    approx_rows: 950,
                    columns: vec![
                        ColumnInfo {
                            name: "TABLE_SCHEMA".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "TABLE_NAME".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "COLUMN_NAME".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: true,
                            default_value: None,
                            extra: String::new(),
                        },
                        ColumnInfo {
                            name: "DATA_TYPE".to_string(),
                            data_type: "varchar(64)".to_string(),
                            is_nullable: false,
                            is_primary_key: false,
                            default_value: None,
                            extra: String::new(),
                        },
                    ],
                    foreign_keys: vec![],
                    indexes: vec![],
                },
            ],
            ..Default::default()
        };
    }

    DatabaseSchema {
        name: "ecommerce_prod".to_string(),
        views: vec![crate::db::ViewInfo {
            name: "v_high_value_orders".to_string(),
            definer: "demo_admin@%".to_string(),
            is_updatable: "NO".to_string(),
            definition: Some(
                "SELECT id, user_id, total_amount, status FROM orders WHERE total_amount >= 100"
                    .to_string(),
            ),
        }],
        procedures: vec![crate::db::RoutineInfo {
            name: "sp_customer_summary".to_string(),
            routine_type: "PROCEDURE".to_string(),
            data_type: String::new(),
            definer: "demo_admin@%".to_string(),
            definition: "SELECT COALESCE(SUM(total_amount), 0) INTO p_total FROM orders WHERE user_id = p_user_id".to_string(),
        }],
        tables: vec![
            TableSchema {
                name: "users".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 8,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "full_name".to_string(),
                        data_type: "varchar(120)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "email".to_string(),
                        data_type: "varchar(180)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "country".to_string(),
                        data_type: "char(2)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("US".to_string()),
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "plan_tier".to_string(),
                        data_type: "enum('free','pro','enterprise')".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("free".to_string()),
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "created_at".to_string(),
                        data_type: "timestamp".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("CURRENT_TIMESTAMP".to_string()),
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![],
                indexes: vec![
                    IndexInfo {
                        index_name: "PRIMARY".to_string(),
                        column_name: "id".to_string(),
                        non_unique: false,
                        index_type: "BTREE".to_string(),
                    },
                    IndexInfo {
                        index_name: "idx_users_email".to_string(),
                        column_name: "email".to_string(),
                        non_unique: false,
                        index_type: "BTREE".to_string(),
                    },
                ],
            },
            TableSchema {
                name: "products".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 6,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "sku".to_string(),
                        data_type: "varchar(40)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "name".to_string(),
                        data_type: "varchar(160)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "category".to_string(),
                        data_type: "varchar(60)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "unit_price".to_string(),
                        data_type: "decimal(10,2)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "stock".to_string(),
                        data_type: "int".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("0".to_string()),
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![],
                indexes: vec![IndexInfo {
                    index_name: "PRIMARY".to_string(),
                    column_name: "id".to_string(),
                    non_unique: false,
                    index_type: "BTREE".to_string(),
                }],
            },
            TableSchema {
                name: "orders".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 7,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "user_id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "status".to_string(),
                        data_type: "enum('pending','paid','shipped','cancelled')".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("pending".to_string()),
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "total_amount".to_string(),
                        data_type: "decimal(12,2)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "created_at".to_string(),
                        data_type: "timestamp".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![ForeignKeyInfo {
                    constraint_name: "fk_orders_user_id".to_string(),
                    column_name: "user_id".to_string(),
                    referenced_table: "users".to_string(),
                    referenced_column: "id".to_string(),
                }],
                indexes: vec![
                    IndexInfo {
                        index_name: "PRIMARY".to_string(),
                        column_name: "id".to_string(),
                        non_unique: false,
                        index_type: "BTREE".to_string(),
                    },
                    IndexInfo {
                        index_name: "idx_orders_user_status".to_string(),
                        column_name: "user_id".to_string(),
                        non_unique: true,
                        index_type: "BTREE".to_string(),
                    },
                ],
            },
            TableSchema {
                name: "order_items".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 8,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "order_id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "product_id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "quantity".to_string(),
                        data_type: "int unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: Some("1".to_string()),
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "unit_price".to_string(),
                        data_type: "decimal(10,2)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![
                    ForeignKeyInfo {
                        constraint_name: "fk_items_order_id".to_string(),
                        column_name: "order_id".to_string(),
                        referenced_table: "orders".to_string(),
                        referenced_column: "id".to_string(),
                    },
                    ForeignKeyInfo {
                        constraint_name: "fk_items_product_id".to_string(),
                        column_name: "product_id".to_string(),
                        referenced_table: "products".to_string(),
                        referenced_column: "id".to_string(),
                    },
                ],
                indexes: vec![IndexInfo {
                    index_name: "PRIMARY".to_string(),
                    column_name: "id".to_string(),
                    non_unique: false,
                    index_type: "BTREE".to_string(),
                }],
            },
            TableSchema {
                name: "payments".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 5,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "order_id".to_string(),
                        data_type: "bigint unsigned".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "provider".to_string(),
                        data_type: "varchar(40)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "amount".to_string(),
                        data_type: "decimal(12,2)".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "paid_at".to_string(),
                        data_type: "timestamp".to_string(),
                        is_nullable: true,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![ForeignKeyInfo {
                    constraint_name: "fk_payments_order_id".to_string(),
                    column_name: "order_id".to_string(),
                    referenced_table: "orders".to_string(),
                    referenced_column: "id".to_string(),
                }],
                indexes: vec![],
            },
        ],
        ..Default::default()
    }
}

fn demo_users_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Integer(1),
            CellValue::Text("Elena Rostova".into()),
            CellValue::Text("elena.rostova@acme.io".into()),
            CellValue::Text("ES".into()),
            CellValue::Text("enterprise".into()),
            CellValue::Text("2025-09-12 10:14:22".into()),
        ],
        vec![
            CellValue::Integer(2),
            CellValue::Text("Mateo Valdes".into()),
            CellValue::Text("mateo@valdes.dev".into()),
            CellValue::Text("AR".into()),
            CellValue::Text("pro".into()),
            CellValue::Text("2025-10-03 14:30:05".into()),
        ],
        vec![
            CellValue::Integer(3),
            CellValue::Text("Sofia Lindqvist".into()),
            CellValue::Text("sofia@nordiccloud.se".into()),
            CellValue::Text("SE".into()),
            CellValue::Text("enterprise".into()),
            CellValue::Text("2025-11-19 08:45:10".into()),
        ],
        vec![
            CellValue::Integer(4),
            CellValue::Text("Lucas Mendoza".into()),
            CellValue::Text("lucas.mendoza@fintech.mx".into()),
            CellValue::Text("MX".into()),
            CellValue::Text("pro".into()),
            CellValue::Text("2026-01-08 19:12:49".into()),
        ],
        vec![
            CellValue::Integer(5),
            CellValue::Text("Valentina Rios".into()),
            CellValue::Text("vrios@biotech.cl".into()),
            CellValue::Text("CL".into()),
            CellValue::Text("free".into()),
            CellValue::Text("2026-02-14 11:02:33".into()),
        ],
        vec![
            CellValue::Integer(6),
            CellValue::Text("David Chen".into()),
            CellValue::Text("dchen@hyperion.ai".into()),
            CellValue::Text("US".into()),
            CellValue::Text("enterprise".into()),
            CellValue::Text("2026-03-01 16:50:00".into()),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM users".into(),
        database: "ecommerce_prod".into(),
        columns: vec![
            "id".into(),
            "full_name".into(),
            "email".into(),
            "country".into(),
            "plan_tier".into(),
            "created_at".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 2,
        timing: None,
        editable_table: Some("users".into()),
        primary_key_column: Some("id".into()),
        status_message: "6 rows returned in 2 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_products_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Integer(101),
            CellValue::Text("NVME-4TB-PRO".into()),
            CellValue::Text("Enterprise NVMe PCIe 5.0 4TB SSD".into()),
            CellValue::Text("Storage".into()),
            CellValue::Float(429.90),
            CellValue::Integer(48),
        ],
        vec![
            CellValue::Integer(102),
            CellValue::Text("GPU-MI300X".into()),
            CellValue::Text("AI Accelerator 192GB HBM3".into()),
            CellValue::Text("Compute".into()),
            CellValue::Float(14500.00),
            CellValue::Integer(6),
        ],
        vec![
            CellValue::Integer(103),
            CellValue::Text("RAM-DDR5-128G".into()),
            CellValue::Text("ECC DDR5 128GB 6400MHz Kit".into()),
            CellValue::Text("Memory".into()),
            CellValue::Float(580.00),
            CellValue::Integer(92),
        ],
        vec![
            CellValue::Integer(104),
            CellValue::Text("SW-100G-QSFP".into()),
            CellValue::Text("Top-of-Rack Switch 32x100GbE".into()),
            CellValue::Text("Networking".into()),
            CellValue::Float(3190.00),
            CellValue::Integer(14),
        ],
        vec![
            CellValue::Integer(105),
            CellValue::Text("UPS-3000VA-LI".into()),
            CellValue::Text("2U Rack Lithium Online UPS 3000VA".into()),
            CellValue::Text("Power".into()),
            CellValue::Float(1290.50),
            CellValue::Integer(21),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM products".into(),
        database: "ecommerce_prod".into(),
        columns: vec![
            "id".into(),
            "sku".into(),
            "name".into(),
            "category".into(),
            "unit_price".into(),
            "stock".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: Some("products".into()),
        primary_key_column: Some("id".into()),
        status_message: "5 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_orders_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Integer(5001),
            CellValue::Integer(1),
            CellValue::Text("paid".into()),
            CellValue::Float(3619.80),
            CellValue::Text("2026-10-15 09:20:11".into()),
        ],
        vec![
            CellValue::Integer(5002),
            CellValue::Integer(2),
            CellValue::Text("paid".into()),
            CellValue::Float(1009.90),
            CellValue::Text("2026-10-18 17:44:02".into()),
        ],
        vec![
            CellValue::Integer(5003),
            CellValue::Integer(3),
            CellValue::Text("shipped".into()),
            CellValue::Float(14500.00),
            CellValue::Text("2026-10-21 12:05:39".into()),
        ],
        vec![
            CellValue::Integer(5004),
            CellValue::Integer(1),
            CellValue::Text("paid".into()),
            CellValue::Float(1290.50),
            CellValue::Text("2026-11-01 15:11:28".into()),
        ],
        vec![
            CellValue::Integer(5005),
            CellValue::Integer(4),
            CellValue::Text("pending".into()),
            CellValue::Float(580.00),
            CellValue::Text("2026-11-08 20:31:00".into()),
        ],
        vec![
            CellValue::Integer(5006),
            CellValue::Integer(6),
            CellValue::Text("paid".into()),
            CellValue::Float(17690.00),
            CellValue::Text("2026-11-09 11:18:45".into()),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM orders".into(),
        database: "ecommerce_prod".into(),
        columns: vec![
            "id".into(),
            "user_id".into(),
            "status".into(),
            "total_amount".into(),
            "created_at".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 2,
        timing: None,
        editable_table: Some("orders".into()),
        primary_key_column: Some("id".into()),
        status_message: "6 rows returned in 2 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_order_items_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Integer(1),
            CellValue::Integer(5001),
            CellValue::Integer(104),
            CellValue::Integer(1),
            CellValue::Float(3190.00),
        ],
        vec![
            CellValue::Integer(2),
            CellValue::Integer(5001),
            CellValue::Integer(101),
            CellValue::Integer(1),
            CellValue::Float(429.80),
        ],
        vec![
            CellValue::Integer(3),
            CellValue::Integer(5002),
            CellValue::Integer(103),
            CellValue::Integer(1),
            CellValue::Float(580.00),
        ],
        vec![
            CellValue::Integer(4),
            CellValue::Integer(5003),
            CellValue::Integer(102),
            CellValue::Integer(1),
            CellValue::Float(14500.00),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM order_items".into(),
        database: "ecommerce_prod".into(),
        columns: vec![
            "id".into(),
            "order_id".into(),
            "product_id".into(),
            "quantity".into(),
            "unit_price".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: Some("order_items".into()),
        primary_key_column: Some("id".into()),
        status_message: "4 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_payments_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Integer(901),
            CellValue::Integer(5001),
            CellValue::Text("stripe".into()),
            CellValue::Float(3619.80),
            CellValue::Text("2026-10-15 09:20:45".into()),
        ],
        vec![
            CellValue::Integer(902),
            CellValue::Integer(5002),
            CellValue::Text("adyen".into()),
            CellValue::Float(1009.90),
            CellValue::Text("2026-10-18 17:44:22".into()),
        ],
        vec![
            CellValue::Integer(903),
            CellValue::Integer(5006),
            CellValue::Text("wire_transfer".into()),
            CellValue::Float(17690.00),
            CellValue::Text("2026-11-09 11:19:02".into()),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM payments".into(),
        database: "ecommerce_prod".into(),
        columns: vec![
            "id".into(),
            "order_id".into(),
            "provider".into(),
            "amount".into(),
            "paid_at".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: Some("payments".into()),
        primary_key_column: Some("id".into()),
        status_message: "3 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_events_daily_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Text("2026-11-10".into()),
            CellValue::Text("organic_search".into()),
            CellValue::Integer(4820),
            CellValue::Float(4.25),
        ],
        vec![
            CellValue::Text("2026-11-10".into()),
            CellValue::Text("paid_ads".into()),
            CellValue::Integer(3110),
            CellValue::Float(6.80),
        ],
        vec![
            CellValue::Text("2026-11-10".into()),
            CellValue::Text("social_media".into()),
            CellValue::Integer(2450),
            CellValue::Float(2.90),
        ],
        vec![
            CellValue::Text("2026-11-10".into()),
            CellValue::Text("direct_referral".into()),
            CellValue::Integer(1920),
            CellValue::Float(5.10),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM events_daily".into(),
        database: "analytics_dw".into(),
        columns: vec![
            "event_date".into(),
            "channel".into(),
            "active_users".into(),
            "conversion_rate".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: None,
        primary_key_column: None,
        status_message: "4 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_pageviews_summary_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Text("/".into()),
            CellValue::Integer(42000),
            CellValue::Float(45.2),
        ],
        vec![
            CellValue::Text("/pricing".into()),
            CellValue::Integer(18500),
            CellValue::Float(78.5),
        ],
        vec![
            CellValue::Text("/docs/quickstart".into()),
            CellValue::Integer(12300),
            CellValue::Float(195.0),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM pageviews_summary".into(),
        database: "analytics_dw".into(),
        columns: vec!["path".into(), "views".into(), "avg_time_sec".into()],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: Some("pageviews_summary".into()),
        primary_key_column: Some("path".into()),
        status_message: "3 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_tables_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("users".into()),
            CellValue::Text("BASE TABLE".into()),
            CellValue::Text("InnoDB".into()),
        ],
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("products".into()),
            CellValue::Text("BASE TABLE".into()),
            CellValue::Text("InnoDB".into()),
        ],
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("orders".into()),
            CellValue::Text("BASE TABLE".into()),
            CellValue::Text("InnoDB".into()),
        ],
        vec![
            CellValue::Text("analytics_dw".into()),
            CellValue::Text("events_daily".into()),
            CellValue::Text("BASE TABLE".into()),
            CellValue::Text("InnoDB".into()),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM information_schema.TABLES".into(),
        database: "information_schema".into(),
        columns: vec![
            "TABLE_SCHEMA".into(),
            "TABLE_NAME".into(),
            "TABLE_TYPE".into(),
            "ENGINE".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: None,
        primary_key_column: None,
        status_message: "4 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

fn demo_columns_table() -> QueryResult {
    let rows = vec![
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("users".into()),
            CellValue::Text("id".into()),
            CellValue::Text("bigint unsigned".into()),
        ],
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("users".into()),
            CellValue::Text("full_name".into()),
            CellValue::Text("varchar(100)".into()),
        ],
        vec![
            CellValue::Text("ecommerce_prod".into()),
            CellValue::Text("users".into()),
            CellValue::Text("email".into()),
            CellValue::Text("varchar(150)".into()),
        ],
        vec![
            CellValue::Text("analytics_dw".into()),
            CellValue::Text("events_daily".into()),
            CellValue::Text("event_date".into()),
            CellValue::Text("date".into()),
        ],
    ];
    QueryResult {
        result_id: crate::db::next_result_id(),
        sql: "SELECT * FROM information_schema.COLUMNS".into(),
        database: "information_schema".into(),
        columns: vec![
            "TABLE_SCHEMA".into(),
            "TABLE_NAME".into(),
            "COLUMN_NAME".into(),
            "DATA_TYPE".into(),
        ],
        rows,
        affected_rows: 0,
        last_insert_id: None,
        duration_ms: 1,
        timing: None,
        editable_table: None,
        primary_key_column: None,
        status_message: "4 rows returned in 1 ms (Sandbox)".into(),
        truncated: false,
    }
}

pub(crate) fn execute_demo_query(
    store: &DemoStore,
    database: &str,
    sql: &str,
    schema: Option<&DatabaseSchema>,
    max_rows: Option<usize>,
) -> Result<QueryResult> {
    let mut res = execute_demo_query_inner(store, database, sql, schema)?;
    if let Some(cap) = max_rows
        && res.rows.len() > cap
    {
        res.rows.truncate(cap);
        res.truncated = true;
        res.status_message =
            format!("Showing first {cap} rows (result truncated at max_rows = {cap})");
    }
    Ok(res)
}

fn strip_leading_sql_comments(sql: &str) -> &str {
    let mut s = sql.trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("--") {
            s = match rest.find('\n') {
                Some(idx) => rest[idx + 1..].trim_start(),
                None => "",
            };
        } else if let Some(rest) = s.strip_prefix('#') {
            s = match rest.find('\n') {
                Some(idx) => rest[idx + 1..].trim_start(),
                None => "",
            };
        } else if let Some(rest) = s.strip_prefix("/*") {
            s = match rest.find("*/") {
                Some(idx) => rest[idx + 2..].trim_start(),
                None => "",
            };
        } else {
            break;
        }
    }
    s
}

fn apply_demo_where(result: &mut QueryResult, where_clause: &str) {
    // Support simple `<col> = <val>` predicates joined by AND with exact column-name matching.
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let chars: Vec<char> = where_clause.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\'' {
            in_single = !in_single;
            cur.push(ch);
            i += 1;
            continue;
        }
        if !in_single
            && (i == 0 || chars[i - 1].is_whitespace())
            && chars
                .get(i..i + 3)
                .is_some_and(|w| w.iter().collect::<String>().eq_ignore_ascii_case("AND"))
            && chars.get(i + 3).is_some_and(|c| c.is_whitespace())
        {
            parts.push(std::mem::take(&mut cur));
            i += 3;
            continue;
        }
        cur.push(ch);
        i += 1;
    }
    if !cur.trim().is_empty() {
        parts.push(cur);
    }

    for part in parts {
        let part = part.trim().trim_end_matches(';').trim();
        let Some((lhs, rhs)) = part.split_once('=') else {
            continue;
        };
        let col_name = lhs
            .trim()
            .rsplit('.')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches(|c| c == '`' || c == '"');
        let Some(col_idx) = result
            .columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(col_name))
        else {
            continue;
        };
        let raw_val = rhs.trim();
        let is_quoted = raw_val.len() >= 2 && raw_val.starts_with('\'') && raw_val.ends_with('\'');
        if is_quoted {
            let unquoted = raw_val[1..raw_val.len() - 1].replace("''", "'");
            result.rows.retain(|r| {
                r.get(col_idx)
                    .is_some_and(|c| c.display_text().eq_ignore_ascii_case(&unquoted))
            });
        } else if let Ok(iv) = raw_val.parse::<i64>() {
            result.rows.retain(|r| match r.get(col_idx) {
                Some(CellValue::Integer(n)) => *n == iv,
                Some(CellValue::Float(f)) => (*f - iv as f64).abs() < f64::EPSILON,
                _ => false,
            });
        } else if let Ok(fv) = raw_val.parse::<f64>() {
            result.rows.retain(|r| match r.get(col_idx) {
                Some(CellValue::Float(f)) => (*f - fv).abs() < 1e-9,
                Some(CellValue::Integer(n)) => (*n as f64 - fv).abs() < 1e-9,
                _ => false,
            });
        } else if raw_val.eq_ignore_ascii_case("true") || raw_val.eq_ignore_ascii_case("false") {
            let target = raw_val.to_ascii_lowercase();
            result.rows.retain(|r| {
                r.get(col_idx)
                    .is_some_and(|c| c.display_text().eq_ignore_ascii_case(&target))
            });
        }
    }
}

fn parse_demo_limit_offset(lower_after_limit: &str) -> (usize, Option<usize>) {
    let clean = lower_after_limit
        .split(';')
        .next()
        .unwrap_or(lower_after_limit)
        .trim();
    if let Some((a, b)) = clean.split_once(',') {
        let offset = a.trim().parse::<usize>().unwrap_or(0);
        let count = b
            .split_whitespace()
            .next()
            .and_then(|s| s.parse::<usize>().ok());
        return (offset, count);
    }
    let tokens: Vec<&str> = clean.split_whitespace().collect();
    let count = tokens.first().and_then(|s| s.parse::<usize>().ok());
    let offset = if tokens.get(1).is_some_and(|t| *t == "offset") {
        tokens
            .get(2)
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0)
    } else {
        0
    };
    (offset, count)
}

fn execute_demo_query_inner(
    store: &DemoStore,
    database: &str,
    sql: &str,
    schema: Option<&DatabaseSchema>,
) -> Result<QueryResult> {
    let stripped = strip_leading_sql_comments(sql);
    let lower = stripped.to_lowercase();
    let guard = store
        .tables
        .lock()
        .map_err(|_| anyhow!("Demo table store poisoned"))?;

    if lower.starts_with("show databases") || lower.starts_with("show schemas") {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec!["Database".into()],
            rows: vec![
                vec![CellValue::Text("ecommerce_prod".into())],
                vec![CellValue::Text("analytics_dw".into())],
                vec![CellValue::Text("information_schema".into())],
            ],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: "3 databases discovered in 1 ms (Sandbox)".into(),
            truncated: false,
        });
    }

    if lower.starts_with("show tables") {
        let col = format!("Tables_in_{database}");
        let tables_list = match database {
            "analytics_dw" => vec!["events_daily", "pageviews_summary"],
            "information_schema" => vec!["COLUMNS", "TABLES"],
            _ => vec![
                "users",
                "products",
                "orders",
                "order_items",
                "payments",
                "v_high_value_orders",
            ],
        };
        let rows = tables_list
            .into_iter()
            .map(|t| vec![CellValue::Text(t.into())])
            .collect();
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![col],
            rows,
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: "Tables listed in 1 ms (Sandbox)".into(),
            truncated: false,
        });
    }

    if lower.starts_with("use ") {
        let target = stripped[4..]
            .trim()
            .trim_matches(|c| c == ';' || c == '`' || c == ' ');
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: target.to_string(),
            columns: vec![],
            rows: vec![],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: format!("Database changed to `{target}` (Sandbox)"),
            truncated: false,
        });
    }

    if lower.starts_with("select database()") {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec!["DATABASE()".into()],
            rows: vec![vec![CellValue::Text(database.to_string())]],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: "1 row in set (Sandbox)".into(),
            truncated: false,
        });
    }

    if lower.starts_with("explain") {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![
                "id".into(),
                "select_type".into(),
                "table".into(),
                "type".into(),
                "possible_keys".into(),
                "key".into(),
                "rows".into(),
                "Extra".into(),
            ],
            rows: vec![
                vec![
                    CellValue::Integer(1),
                    CellValue::Text("SIMPLE".into()),
                    CellValue::Text("u".into()),
                    CellValue::Text("ALL".into()),
                    CellValue::Text("PRIMARY".into()),
                    CellValue::Null,
                    CellValue::Integer(6),
                    CellValue::Text("Using temporary; Using filesort".into()),
                ],
                vec![
                    CellValue::Integer(1),
                    CellValue::Text("SIMPLE".into()),
                    CellValue::Text("o".into()),
                    CellValue::Text("ref".into()),
                    CellValue::Text("idx_orders_user_status".into()),
                    CellValue::Text("idx_orders_user_status".into()),
                    CellValue::Integer(2),
                    CellValue::Text("Using where".into()),
                ],
            ],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: "EXPLAIN execution plan generated in 1 ms (Sandbox)".into(),
            truncated: false,
        });
    }

    if lower.starts_with("show create table") {
        let tbl = stripped
            .split_whitespace()
            .last()
            .unwrap_or("users")
            .trim_matches(|c| c == '`' || c == '"' || c == ';')
            .rsplit('.')
            .next()
            .unwrap_or("users");
        let built = schema
            .cloned()
            .unwrap_or_else(|| build_demo_schema(database));
        let Some(tbl_schema) = built
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(tbl))
        else {
            return Err(anyhow!(
                "Table `{database}.{tbl}` doesn't exist in Sandbox."
            ));
        };
        let ddl = crate::export::format_table_create_ddl(tbl_schema);
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec!["Table".into(), "Create Table".into()],
            rows: vec![vec![
                CellValue::Text(tbl_schema.name.clone()),
                CellValue::Text(ddl),
            ]],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: "DDL fetched in 1 ms (Sandbox)".into(),
            truncated: false,
        });
    }

    // Route DML/DDL statements BEFORE SELECT/table matching so e.g. `DELETE FROM users` isn't misread as SELECT * FROM users.
    if lower.starts_with("insert into")
        || lower.starts_with("update ")
        || lower.starts_with("delete from")
    {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![],
            rows: vec![],
            affected_rows: 1,
            last_insert_id: if lower.starts_with("insert into") {
                Some(101)
            } else {
                None
            },
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: format!(
                "1 row affected at {} (Sandbox — simulated DML)",
                chrono::Local::now().format("%H:%M:%S")
            ),
            truncated: false,
        });
    }

    if lower.starts_with("create ")
        || lower.starts_with("alter ")
        || lower.starts_with("drop ")
        || lower.starts_with("truncate ")
    {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![],
            rows: vec![],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 2,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: format!(
                "Query OK, 0 rows affected at {} (Sandbox — simulated DDL)",
                chrono::Local::now().format("%H:%M:%S")
            ),
            truncated: false,
        });
    }

    // Only SELECT statements are handled by the read paths below.
    if !lower.starts_with("select") {
        return Err(anyhow!(
            "Unsupported SQL statement in Sandbox Demo mode. Try SELECT, SHOW, EXPLAIN, INSERT, UPDATE, DELETE, or DDL."
        ));
    }

    // Check for scalar / function expressions like SELECT 1, SELECT NOW(), SELECT VERSION()
    if !lower.contains("from") {
        let expr = stripped[6..].trim().trim_end_matches(';');
        let (col_name, val) = match expr.to_lowercase().as_str() {
            "version()" | "@@version" => (
                "VERSION()",
                CellValue::Text("8.0.36-SQL-Rusty-Sandbox".into()),
            ),
            "now()" | "current_timestamp()" => (
                "NOW()",
                CellValue::Text(chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()),
            ),
            "user()" | "current_user()" => {
                ("USER()", CellValue::Text("demo_admin@localhost".into()))
            }
            "connection_id()" => ("CONNECTION_ID()", CellValue::Integer(1)),
            _ => (expr, CellValue::Text(expr.to_string())),
        };
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![col_name.to_string()],
            rows: vec![vec![val]],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: format!(
                "1 row in set at {} (Sandbox)",
                chrono::Local::now().format("%H:%M:%S")
            ),
            truncated: false,
        });
    }

    if lower.contains("join") && lower.contains("users") && lower.contains("orders") {
        return Ok(QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: vec![
                "id".into(),
                "full_name".into(),
                "email".into(),
                "country".into(),
                "total_orders".into(),
                "lifetime_value".into(),
            ],
            rows: vec![
                vec![
                    CellValue::Integer(6),
                    CellValue::Text("David Chen".into()),
                    CellValue::Text("dchen@hyperion.ai".into()),
                    CellValue::Text("US".into()),
                    CellValue::Integer(1),
                    CellValue::Float(17690.00),
                ],
                vec![
                    CellValue::Integer(1),
                    CellValue::Text("Elena Rostova".into()),
                    CellValue::Text("elena.rostova@acme.io".into()),
                    CellValue::Text("ES".into()),
                    CellValue::Integer(2),
                    CellValue::Float(4910.30),
                ],
                vec![
                    CellValue::Integer(2),
                    CellValue::Text("Mateo Valdes".into()),
                    CellValue::Text("mateo@valdes.dev".into()),
                    CellValue::Text("AR".into()),
                    CellValue::Integer(1),
                    CellValue::Float(1009.90),
                ],
            ],
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 3,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: format!(
                "3 aggregated rows in 3 ms at {} (Sandbox)",
                chrono::Local::now().format("%H:%M:%S")
            ),
            truncated: false,
        });
    }

    // View support: v_high_value_orders
    if lower.contains("v_high_value_orders")
        && let Some(orders) = guard.get("orders")
    {
        let keep_cols = ["id", "user_id", "total_amount", "status"];
        let indices: Vec<usize> = keep_cols
            .iter()
            .filter_map(|cn| {
                orders
                    .columns
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(cn))
            })
            .collect();
        let amount_idx = orders
            .columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case("total_amount"));
        let rows: Vec<Vec<CellValue>> = orders
            .rows
            .iter()
            .filter(|r| {
                amount_idx.and_then(|i| r.get(i)).is_some_and(|v| match v {
                    CellValue::Float(f) => *f >= 100.0,
                    CellValue::Integer(n) => *n >= 100,
                    _ => false,
                })
            })
            .map(|r| {
                indices
                    .iter()
                    .map(|&i| r.get(i).cloned().unwrap_or(CellValue::Null))
                    .collect()
            })
            .collect();
        let mut view_res = QueryResult {
            result_id: crate::db::next_result_id(),
            sql: sql.to_string(),
            database: database.to_string(),
            columns: keep_cols.iter().map(|s| s.to_string()).collect(),
            rows,
            affected_rows: 0,
            last_insert_id: None,
            duration_ms: 1,
            timing: None,
            editable_table: None,
            primary_key_column: None,
            status_message: String::new(),
            truncated: false,
        };
        if let Some((_, where_part)) = lower.split_once(" where ") {
            let where_clean = where_part
                .split("order by")
                .next()
                .unwrap_or(where_part)
                .split("limit")
                .next()
                .unwrap_or(where_part);
            apply_demo_where(&mut view_res, where_clean);
        }
        if lower.contains("count(") && !lower.contains("group by") {
            let total = view_res.rows.len() as i64;
            return Ok(QueryResult {
                result_id: crate::db::next_result_id(),
                sql: sql.to_string(),
                database: database.to_string(),
                columns: vec!["COUNT(*)".to_string()],
                rows: vec![vec![CellValue::Integer(total)]],
                affected_rows: 0,
                last_insert_id: None,
                duration_ms: 1,
                timing: None,
                editable_table: None,
                primary_key_column: None,
                status_message: format!(
                    "1 row in set at {} (Sandbox)",
                    chrono::Local::now().format("%H:%M:%S")
                ),
                truncated: false,
            });
        }
        if let Some((_, limit_part)) = lower.split_once(" limit ") {
            let (offset, count) = parse_demo_limit_offset(limit_part);
            if offset > 0 {
                let start = offset.min(view_res.rows.len());
                view_res.rows = view_res.rows.split_off(start);
            }
            if let Some(lim) = count {
                view_res.rows.truncate(lim);
            }
        }
        view_res.status_message = format!(
            "{} row(s) returned in 1 ms at {} (Sandbox)",
            view_res.rows.len(),
            chrono::Local::now().format("%H:%M:%S")
        );
        return Ok(view_res);
    }

    // Direct table matching ordered from longest to shortest name
    let known_tables = [
        "pageviews_summary",
        "events_daily",
        "order_items",
        "payments",
        "products",
        "orders",
        "users",
        "tables",
        "columns",
    ];

    for &tname in &known_tables {
        let matches_from = lower.contains(&format!("from {tname}"))
            || lower.contains(&format!("from `{tname}`"))
            || lower.contains(&format!(".{tname}"))
            || lower.contains(&format!(".`{tname}`"));
        if matches_from && let Some(res) = guard.get(tname) {
            let mut cloned = res.clone();
            cloned.result_id = crate::db::next_result_id();
            cloned.sql = sql.to_string();

            // Apply WHERE before COUNT(*) and LIMIT
            if let Some((_, where_part)) = stripped
                .to_ascii_lowercase()
                .split_once(" where ")
                .map(|(l, _)| ((), &stripped[l.len() + 7..]))
            {
                let where_lower = where_part.to_ascii_lowercase();
                let cut_pos = where_lower
                    .find(" order by ")
                    .into_iter()
                    .chain(where_lower.find(" limit "))
                    .chain(where_lower.find(" group by "))
                    .min()
                    .unwrap_or(where_part.len());
                apply_demo_where(&mut cloned, &where_part[..cut_pos]);
            }

            if lower.contains("count(") && !lower.contains("group by") {
                let total = cloned.rows.len();
                return Ok(QueryResult {
                    result_id: crate::db::next_result_id(),
                    sql: sql.to_string(),
                    database: database.to_string(),
                    columns: vec!["COUNT(*)".to_string()],
                    rows: vec![vec![CellValue::Integer(total as i64)]],
                    affected_rows: 0,
                    last_insert_id: None,
                    duration_ms: 1,
                    timing: None,
                    editable_table: None,
                    primary_key_column: None,
                    status_message: format!(
                        "1 row in set at {} (Sandbox)",
                        chrono::Local::now().format("%H:%M:%S")
                    ),
                    truncated: false,
                });
            }

            if let Some((_, limit_part)) = lower.split_once(" limit ") {
                let (offset, count) = parse_demo_limit_offset(limit_part);
                if offset > 0 {
                    let start = offset.min(cloned.rows.len());
                    cloned.rows = cloned.rows.split_off(start);
                }
                if let Some(limit_n) = count {
                    cloned.rows.truncate(limit_n);
                }
            }

            cloned.status_message = format!(
                "{} row(s) returned in 1 ms at {} (Sandbox)",
                cloned.rows.len(),
                chrono::Local::now().format("%H:%M:%S")
            );
            return Ok(cloned);
        }
    }

    Err(anyhow!(
        "Table '{database}.{}' doesn't exist (or syntax not recognized by Sandbox). Available tables in `{database}`: {}",
        stripped
            .split_whitespace()
            .last()
            .unwrap_or("unknown")
            .trim_matches(';'),
        match database {
            "analytics_dw" => "events_daily, pageviews_summary",
            "information_schema" => "TABLES, COLUMNS",
            _ => "users, products, orders, order_items, payments, v_high_value_orders",
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demo_query_respects_max_rows_and_sets_truncated() {
        let store = DemoStore::default();
        let full = execute_demo_query(&store, "ecommerce_prod", "SELECT * FROM users", None, None)
            .expect("full demo query");
        assert!(!full.truncated);
        assert!(full.rows.len() > 2);

        let capped = execute_demo_query(
            &store,
            "ecommerce_prod",
            "SELECT * FROM users",
            None,
            Some(2),
        )
        .expect("capped demo query");
        assert!(capped.truncated);
        assert_eq!(capped.rows.len(), 2);
        assert!(capped.status_message.contains("max_rows = 2"));
    }

    #[test]
    fn test_demo_schema_includes_views_and_procedures() {
        let schema = build_demo_schema("ecommerce_prod");
        assert!(schema.views.iter().any(|v| v.name == "v_high_value_orders"));
        assert!(
            schema
                .procedures
                .iter()
                .any(|p| p.name == "sp_customer_summary")
        );
    }

    #[test]
    fn test_regression_comments_limit_offset_and_unsupported_sql() {
        let store = DemoStore::default();
        let with_comment = execute_demo_query(
            &store,
            "ecommerce_prod",
            "-- leading comment\n/* block */\nSELECT * FROM users LIMIT 1, 2",
            None,
            None,
        )
        .expect("commented SELECT with LIMIT offset, count");
        assert_eq!(with_comment.rows.len(), 2);

        let err = execute_demo_query(
            &store,
            "ecommerce_prod",
            "FROBNICATE TABLE users",
            None,
            None,
        );
        assert!(err.is_err());

        let dml = execute_demo_query(
            &store,
            "ecommerce_prod",
            "INSERT INTO users (name) VALUES ('test')",
            None,
            None,
        );
        assert!(dml.is_ok());
    }
}
