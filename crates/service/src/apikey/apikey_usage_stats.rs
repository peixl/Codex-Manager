use std::collections::{BTreeSet, HashMap};

use codexmanager_core::{rpc::types::ApiKeyUsageStatSummary, storage::ApiKeyTokenUsageSummary};

use crate::storage_helpers::open_storage;
use crate::{time_bounds, RpcActor};

pub(crate) fn read_api_key_usage_stats_for_actor(
    actor: &RpcActor,
) -> Result<Vec<ApiKeyUsageStatSummary>, String> {
    let storage = open_storage().ok_or_else(|| "open storage failed".to_string())?;
    let (today_start, today_end) = time_bounds::local_day_bounds_ts()?;

    if actor.is_admin() {
        let total_items = storage
            .summarize_request_token_stats_by_key()
            .map_err(|err| format!("summarize api key token stats failed: {err}"))?;
        let today_items = storage
            .summarize_request_token_stats_by_key_and_model(Some(today_start), Some(today_end))
            .map_err(|err| format!("summarize api key today token stats failed: {err}"))?
            .into_iter()
            .map(|item| ApiKeyTokenUsageSummary {
                key_id: item.key_id,
                total_tokens: item.total_tokens,
                estimated_cost_usd: item.estimated_cost_usd,
                last_used_at: None,
            })
            .collect();
        return Ok(map_api_key_usage_stats(total_items, today_items));
    }

    let user_id = actor
        .user_id
        .as_deref()
        .ok_or_else(|| "permission_denied: apikey usage requires user session".to_string())?;
    let total_items = storage
        .summarize_request_token_stats_by_key_for_user(user_id)
        .map_err(|err| format!("summarize api key token stats failed: {err}"))?;
    let key_ids: Vec<String> = total_items
        .iter()
        .map(|item| item.key_id.clone())
        .filter(|key_id| !key_id.trim().is_empty())
        .collect();
    let today_items = storage
        .summarize_request_token_stats_by_key_and_model_for_keys(
            Some(today_start),
            Some(today_end),
            &key_ids,
        )
        .map_err(|err| format!("summarize api key today token stats failed: {err}"))?
        .into_iter()
        .map(|item| ApiKeyTokenUsageSummary {
            key_id: item.key_id,
            total_tokens: item.total_tokens,
            estimated_cost_usd: item.estimated_cost_usd,
            last_used_at: None,
        })
        .collect();

    Ok(map_api_key_usage_stats(total_items, today_items))
}

#[derive(Clone, Copy, Default)]
struct KeyUsageTotals {
    total_tokens: i64,
    estimated_cost_usd: f64,
    last_used_at: Option<i64>,
}

fn merge_usage_by_key(items: Vec<ApiKeyTokenUsageSummary>) -> HashMap<String, KeyUsageTotals> {
    let mut by_key: HashMap<String, KeyUsageTotals> = HashMap::new();
    for item in items {
        let key_id = item.key_id.trim().to_string();
        if key_id.is_empty() {
            continue;
        }
        let entry = by_key.entry(key_id).or_default();
        entry.total_tokens = entry.total_tokens.saturating_add(item.total_tokens.max(0));
        entry.estimated_cost_usd += item.estimated_cost_usd.max(0.0);
        entry.last_used_at = entry.last_used_at.max(item.last_used_at);
    }
    by_key
}

fn map_api_key_usage_stats(
    total_items: Vec<ApiKeyTokenUsageSummary>,
    today_items: Vec<ApiKeyTokenUsageSummary>,
) -> Vec<ApiKeyUsageStatSummary> {
    let total_by_key = merge_usage_by_key(total_items);
    let today_by_key = merge_usage_by_key(today_items);
    let keys: BTreeSet<String> = total_by_key
        .keys()
        .chain(today_by_key.keys())
        .cloned()
        .collect();

    keys.into_iter()
        .map(|key_id| {
            let total = total_by_key.get(&key_id).copied().unwrap_or_default();
            let today = today_by_key.get(&key_id).copied().unwrap_or_default();
            ApiKeyUsageStatSummary {
                key_id,
                today_tokens: today.total_tokens.max(0),
                today_estimated_cost_usd: today.estimated_cost_usd.max(0.0),
                total_tokens: total.total_tokens.max(0),
                estimated_cost_usd: total.estimated_cost_usd.max(0.0),
                last_used_at: total.last_used_at,
            }
        })
        .collect()
}
