//! Z6：HELICS 联合仿真运行、取消与结果读取 HTTP 边界。
//!
//! 运行只接受确认后的研究配置；结果按运行与 dataset 稳定 ID 读取，不接受路径。

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::application::{
    AppState, CosimDatasetPage, CosimExecutionService, CosimRunDeletionPreview, CosimRunView,
    StartCosimRunRequest,
};
use crate::auth::CurrentUser;

use super::ApiError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageQuery {
    pub offset: Option<usize>,
    pub limit: Option<usize>,
}

fn service(state: &AppState) -> Result<&CosimExecutionService, ApiError> {
    state.cosim_execution_service.as_ref().ok_or_else(|| {
        ApiError::public(
            StatusCode::SERVICE_UNAVAILABLE,
            "helics_unavailable",
            "HELICS 联合仿真未配置",
        )
    })
}

/// `POST /api/cosim-studies/{id}/runs`：启动确认后的研究配置。
pub async fn start(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(study_id): Path<i32>,
    Json(body): Json<StartCosimRunRequest>,
) -> Result<Json<CosimRunView>, ApiError> {
    Ok(Json(service(&state)?.start(&user, study_id, body).await?))
}

/// `GET /api/cosim-studies/{id}/runs`：列出当前用户该研究的运行。
pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(study_id): Path<i32>,
) -> Result<Json<Vec<CosimRunView>>, ApiError> {
    Ok(Json(
        service(&state)?.list_for_study(&user.id, study_id).await?,
    ))
}

/// `GET /api/cosim-runs/{id}`：读取运行状态与 dataset 清单。
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
) -> Result<Json<CosimRunView>, ApiError> {
    Ok(Json(service(&state)?.get(&user.id, id).await?))
}

/// `POST /api/cosim-runs/{id}/deletion-preview`：计算终态运行的删除影响并签发确认 token。
pub async fn deletion_preview(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
) -> Result<Json<CosimRunDeletionPreview>, ApiError> {
    Ok(Json(service(&state)?.preview_deletion(&user.id, id).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteQuery {
    pub impact_token: String,
}

/// `DELETE /api/cosim-runs/{id}?impactToken=...`：删除终态运行、结果与冻结输入 artifact。
pub async fn delete(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
    Query(query): Query<DeleteQuery>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .delete(&user.id, id, &query.impact_token)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/cosim-runs/{id}/cancel`：请求取消运行并终止联邦进程组。
pub async fn cancel(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
) -> Result<StatusCode, ApiError> {
    service(&state)?.cancel(&user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/cosim-runs/{id}/datasets/{name}/rows`：分页读取结果 Parquet。
pub async fn rows(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, name)): Path<(i32, String)>,
    Query(query): Query<PageQuery>,
) -> Result<Json<CosimDatasetPage>, ApiError> {
    Ok(Json(
        service(&state)?
            .dataset_page(
                &user.id,
                id,
                &name,
                query.offset.unwrap_or(0),
                query.limit.unwrap_or(100),
            )
            .await?,
    ))
}

/// `GET /api/cosim-runs/{id}/datasets/{name}/download`：下载结果 Parquet。
pub async fn download(
    State(state): State<AppState>,
    user: CurrentUser,
    Path((id, name)): Path<(i32, String)>,
) -> Result<axum::response::Response, ApiError> {
    let path = service(&state)?.dataset_path(&user.id, id, &name).await?;
    let file = std::fs::File::open(path).map_err(|error| ApiError::internal(error.to_string()))?;
    super::attachment::response(
        file,
        "application/vnd.apache.parquet",
        format!("{name}.parquet"),
    )
    .await
}
