use crate::model::definition::{Definition, DefinitionKey, FieldSchema};
use sqlx::{Row, SqlitePool};

#[derive(Debug, thiserror::Error)]
pub enum DefinitionRepoError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),

    #[error("invalid field_schema JSON for {definition}: {source}")]
    InvalidFieldSchema {
        definition: DefinitionKey,
        #[source]
        source: serde_json::Error,
    },
}

#[derive(Debug, Clone)]
pub struct DefinitionRepository {
    pool: SqlitePool,
}

impl DefinitionRepository {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn get_definition(
        &self,
        key: &DefinitionKey,
    ) -> Result<Option<Definition>, DefinitionRepoError> {
        let row = sqlx::query(
            r#"
            SELECT
              id,
              version,
              name,
              parent_definition_id,
              parent_definition_version,
              field_schema
            FROM definitions
            WHERE id = ? AND version = ?
            "#,
        )
        .bind(&key.id)
        .bind(key.version)
        .fetch_optional(&self.pool)
        .await?;

        row.map(row_to_definition).transpose()
    }

    pub async fn list_definitions(&self) -> Result<Vec<Definition>, DefinitionRepoError> {
        let rows = sqlx::query(
            r#"
            SELECT
              id,
              version,
              name,
              parent_definition_id,
              parent_definition_version,
              field_schema
            FROM definitions
            ORDER BY id, version
            "#,
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter().map(row_to_definition).collect()
    }
}

fn row_to_definition(row: sqlx::sqlite::SqliteRow) -> Result<Definition, DefinitionRepoError> {
    let id: String = row.get("id");
    let version: i64 = row.get("version");
    let name: String = row.get("name");
    let parent_definition_id: Option<String> = row.get("parent_definition_id");
    let parent_definition_version: Option<i64> = row.get("parent_definition_version");
    let field_schema_raw: String = row.get("field_schema");

    let key = DefinitionKey::new(id, version);

    let parent = match (parent_definition_id, parent_definition_version) {
        (Some(parent_id), Some(parent_version)) => {
            Some(DefinitionKey::new(parent_id, parent_version))
        }
        _ => None,
    };

    let field_schema =
        serde_json::from_str::<FieldSchema>(&field_schema_raw).map_err(|source| {
            DefinitionRepoError::InvalidFieldSchema {
                definition: key.clone(),
                source,
            }
        })?;

    Ok(Definition {
        key,
        name,
        parent,
        field_schema,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::definition::FieldType;
    use sqlx::SqlitePool;

    async fn test_pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();

        sqlx::query(
            r#"
            CREATE TABLE definitions (
              id TEXT NOT NULL,
              version INTEGER NOT NULL,
              name TEXT NOT NULL,
              parent_definition_id TEXT,
              parent_definition_version INTEGER,
              field_schema TEXT NOT NULL,
              PRIMARY KEY (id, version)
            );
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        pool
    }

    #[tokio::test]
    async fn get_definition_loads_definition_and_parent() {
        let pool = test_pool().await;

        sqlx::query(
            r#"
            INSERT INTO definitions
            (id, version, name, parent_definition_id, parent_definition_version, field_schema)
            VALUES
            ('invoice', 1, 'invoice', NULL, NULL,
             '{"fields":{"vendor":{"type":"string","required":true}}}'),
            ('freelance_invoice', 1, 'freelance_invoice', 'invoice', 1,
             '{"fields":{"project":{"type":"string","required":false}}}');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        let repo = DefinitionRepository::new(pool);

        let loaded = repo
            .get_definition(&DefinitionKey::new("freelance_invoice", 1))
            .await
            .unwrap()
            .unwrap();

        assert_eq!(loaded.key, DefinitionKey::new("freelance_invoice", 1));
        assert_eq!(loaded.parent, Some(DefinitionKey::new("invoice", 1)));
        assert_eq!(
            loaded.field_schema.fields["project"].field_type,
            FieldType::String
        );
    }

    #[tokio::test]
    async fn list_definitions_loads_all_definitions() {
        let pool = test_pool().await;

        sqlx::query(
            r#"
            INSERT INTO definitions
            (id, version, name, parent_definition_id, parent_definition_version, field_schema)
            VALUES
            ('plain_text', 1, 'plain_text', NULL, NULL, '{"fields":{}}'),
            ('generic_pdf', 1, 'generic_pdf', NULL, NULL, '{"fields":{}}');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        let repo = DefinitionRepository::new(pool);
        let definitions = repo.list_definitions().await.unwrap();

        assert_eq!(definitions.len(), 2);
        assert_eq!(definitions[0].key, DefinitionKey::new("generic_pdf", 1));
        assert_eq!(definitions[1].key, DefinitionKey::new("plain_text", 1));
    }

    #[tokio::test]
    async fn invalid_field_schema_returns_error() {
        let pool = test_pool().await;

        sqlx::query(
            r#"
            INSERT INTO definitions
            (id, version, name, parent_definition_id, parent_definition_version, field_schema)
            VALUES
            ('broken', 1, 'broken', NULL, NULL, '{not valid json}');
            "#,
        )
        .execute(&pool)
        .await
        .unwrap();

        let repo = DefinitionRepository::new(pool);
        let result = repo.get_definition(&DefinitionKey::new("broken", 1)).await;

        assert!(matches!(
            result,
            Err(DefinitionRepoError::InvalidFieldSchema { .. })
        ));
    }
}
