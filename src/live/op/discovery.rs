//! Read metadata directly from op. Never forward the external JSON or diagnostics.
use super::*;
use serde::de::DeserializeOwned;

#[derive(Deserialize)]
struct Account {
    account_uuid: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    email: String,
}

#[derive(Deserialize)]
struct Vault {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Document {
    id: String,
    title: String,
}

impl Options {
    pub fn find_sync_document(&self, vault: &str) -> Result<Option<String>> {
        let mut matches = self
            .sync_documents()?
            .into_iter()
            .filter(|(_, id)| id == vault);
        let first = matches.next().map(|(id, _)| id);
        if matches.next().is_some() {
            return Err(Error::NeedInput);
        }
        Ok(first)
    }

    fn list<T: DeserializeOwned>(&self, resource: &str, scope: &[&str]) -> Result<Vec<T>> {
        let mut command = self.base_command()?;
        command
            .args([
                resource,
                "list",
                "--format",
                "json",
                "--cache=false",
                "--no-color",
            ])
            .args(scope);
        let bytes =
            super::super::external::capture(command, None, 4 * 1024 * 1024, Error::OpUnavailable)?;
        serde_json::from_slice(&bytes).map_err(|_| Error::OpUnavailable)
    }

    pub fn accounts(&self) -> Result<Vec<(String, String)>> {
        let accounts = self.list::<Account>("account", &[])?;
        accounts
            .into_iter()
            .map(|a| {
                if !valid_account(&a.account_uuid) {
                    return Err(Error::OpUnavailable);
                }
                let label = format!("{}  {}", a.url, a.email);
                Ok((a.account_uuid, label))
            })
            .collect()
    }

    pub fn vaults(&self) -> Result<Vec<(String, String)>> {
        let account = self.op_account.as_deref().ok_or(Error::NeedInput)?;
        if !valid_account(account) {
            return Err(Error::Invalid);
        }
        self.list::<Vault>("vault", &["--account", account])?
            .into_iter()
            .map(|v| {
                if !valid_id(&v.id) {
                    return Err(Error::OpUnavailable);
                }
                Ok((v.id, v.name))
            })
            .collect()
    }

    pub fn sync_documents(&self) -> Result<Vec<(String, String)>> {
        let scope = self.registration()?;
        let docs = self.list::<Document>(
            "document",
            &["--account", &scope.account, "--vault", &scope.vault],
        )?;
        let mut candidates = Vec::new();
        for doc in docs {
            if let Some(vault) = doc.title.strip_prefix("Kakikake Sync ")
                && super::super::model::valid_id(vault)
            {
                if !valid_id(&doc.id) {
                    return Err(Error::OpUnavailable);
                }
                candidates.push((doc.id, vault.to_owned()));
            }
        }
        Ok(candidates)
    }
}
