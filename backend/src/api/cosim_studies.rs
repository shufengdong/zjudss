//! Z5：多网络 HELICS 研究配置的 HTTP 边界。
//!
//! 所有 handler 按当前用户与会话解析配置；稳定 ID 与精确 revision 由 service
//! 校验。本模块不启动进程，不接收路径或命令。

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;

use crate::application::{
    AppState, ConfirmCosimStudyRequest, CosimStudyService, CosimStudyView, CreateCosimStudyRequest,
    UpdateCosimStudyRequest,
};
use crate::auth::CurrentUser;

use super::ApiError;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelQuery {
    pub expected_revision: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionQuery {
    pub session_id: i32,
}

/// `GET /api/cosim-studies?sessionId=`：恢复当前用户会话最近保存的配置。
pub async fn latest(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(query): Query<SessionQuery>,
) -> Result<Json<Option<CosimStudyView>>, ApiError> {
    Ok(Json(
        service(&state)?.latest(&user.id, query.session_id).await?,
    ))
}

fn service(state: &AppState) -> Result<&CosimStudyService, ApiError> {
    state.cosim_study_service.as_ref().ok_or_else(|| {
        ApiError::public(
            StatusCode::SERVICE_UNAVAILABLE,
            "helics_unavailable",
            "HELICS 联合仿真未配置",
        )
    })
}

/// `POST /api/cosim-studies`：以模板案例创建可编辑研究配置。
pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<CreateCosimStudyRequest>,
) -> Result<Json<CosimStudyView>, ApiError> {
    Ok(Json(service(&state)?.create(&user.id, body).await?))
}

/// `GET /api/cosim-studies/{id}`：读取当前用户研究配置与 revision。
pub async fn get(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
) -> Result<Json<CosimStudyView>, ApiError> {
    Ok(Json(service(&state)?.get(&user.id, id).await?))
}

/// `PUT /api/cosim-studies/{id}`：按精确 revision 整体更新配置。
pub async fn update(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
    Json(body): Json<UpdateCosimStudyRequest>,
) -> Result<Json<CosimStudyView>, ApiError> {
    Ok(Json(service(&state)?.update(&user.id, id, body).await?))
}

/// `POST /api/cosim-studies/{id}/confirm`：冻结当前 revision 并置为 confirmed。
pub async fn confirm(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
    Json(body): Json<ConfirmCosimStudyRequest>,
) -> Result<Json<CosimStudyView>, ApiError> {
    Ok(Json(
        service(&state)?
            .confirm(&user.id, id, body.expected_revision)
            .await?,
    ))
}

/// `DELETE /api/cosim-studies/{id}`：取消未确认研究配置。
pub async fn cancel(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i32>,
    Query(query): Query<CancelQuery>,
) -> Result<StatusCode, ApiError> {
    service(&state)?
        .cancel(&user.id, id, query.expected_revision)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/cosim-studies/templates`：列出当前 HELICS 快照中的 QSTS 模板。
pub async fn templates(
    State(state): State<AppState>,
    _user: CurrentUser,
) -> Result<Json<Vec<crate::application::CosimTemplateView>>, ApiError> {
    Ok(Json(service(&state)?.templates()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HistoryQuery {
    pub session_id: i32,
    #[serde(default)]
    pub offset: usize,
    pub limit: Option<usize>,
}

/// `GET /api/cosim-studies/history`：按会话分页发现旧研究与其运行入口。
pub async fn history(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (studies, next_offset) = service(&state)?
        .history(
            &user.id,
            query.session_id,
            query.offset,
            query.limit.unwrap_or(20),
        )
        .await?;
    Ok(Json(
        serde_json::json!({"studies": studies, "nextOffset": next_offset}),
    ))
}
