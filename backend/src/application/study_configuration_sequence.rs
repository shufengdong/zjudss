// Ordered-stage selectors are instantiated from the bound immutable sequence plan.

const MAX_SEQUENCE_PLAN_ROWS: usize = 1_000;
const MAX_SEQUENCE_REQUEST_ROWS: usize = 10_000;
const MAX_SEQUENCE_METADATA_BYTES: usize = 1024 * 1024;
const MAX_SEQUENCE_RESULT_OPTIONS: usize = 10_000;

fn sequence_budget_error() -> StudyConfigurationError {
    StudyConfigurationService::invalid("result_selection_invalid", "序列元数据或结果选项超出预算")
}

fn add_sequence_json_bytes(
    total: &mut usize,
    value: &impl Serialize,
) -> Result<(), StudyConfigurationError> {
    let bytes = serde_json::to_vec(value)
        .map_err(|_| sequence_budget_error())?
        .len();
    *total = total
        .checked_add(bytes)
        .filter(|total| *total <= MAX_SEQUENCE_METADATA_BYTES)
        .ok_or_else(sequence_budget_error)?;
    Ok(())
}

fn rss_symbol(name: &str) -> bool {
    let mut characters = name.bytes();
    matches!(characters.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && characters.all(|character| character.is_ascii_alphanumeric() || character == b'_')
}

fn validate_sequence_result_metadata(
    facade: &FacadeContract,
    raw_results: &[Value],
    status_selector: &str,
) -> Result<(), StudyConfigurationError> {
    let invalid = || {
        StudyConfigurationService::invalid(
            "configuration_stale",
            "阶段结果公开名称、结果族或选择器映射无效",
        )
    };
    if !rss_symbol(status_selector) || raw_results.len() != facade.results.len() {
        return Err(invalid());
    }
    let mut names = BTreeSet::new();
    let mut family_names = BTreeSet::new();
    for result in raw_results {
        let name = result
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        let public = result
            .get("publicName")
            .and_then(Value::as_str)
            .filter(|name| rss_symbol(name))
            .ok_or_else(invalid)?;
        let template = result
            .get("selectorTemplate")
            .and_then(Value::as_str)
            .ok_or_else(invalid)?;
        if !names.insert(name) || !facade.results.iter().any(|result| result.name == name) {
            return Err(invalid());
        }
        match result.get("stageFamily").and_then(Value::as_str) {
            Some(family)
                if rss_symbol(family)
                    && name == format!("{family}.{public}")
                    && template == format!("<index>.{public}") =>
            {
                if !family_names.insert((family, public)) {
                    return Err(invalid());
                }
            }
            None if name == status_selector
                && public == status_selector
                && template == status_selector => {}
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

struct SequenceStage {
    index: u64,
    id: String,
    family: String,
    bearing: bool,
}

struct SequenceSelection {
    facade: FacadeContract,
    stages: Vec<SequenceStage>,
    defaults: Vec<String>,
    request_input: FacadeInputContract,
    result_field: String,
    stage_field: String,
    status_selector: String,
    public_names: BTreeSet<String>,
}

impl StudyConfigurationService {
    async fn input_rows(
        &self,
        user: &CurrentUser,
        resource_id: &str,
        columns: &[&str],
        max_rows: usize,
    ) -> Result<Vec<serde_json::Map<String, Value>>, StudyConfigurationError> {
        let resource = self.resources.find(&user.id, resource_id, false).await?;
        let declared_rows =
            usize::try_from(resource.resource.row_count).map_err(|_| sequence_budget_error())?;
        if declared_rows > max_rows {
            return Err(sequence_budget_error());
        }
        let download = self
            .data_resources
            .download(user, resource_id, false)
            .await
            .map_err(map_struct_resource_error)?;
        let columns = columns
            .iter()
            .map(|column| (*column).to_string())
            .collect::<Vec<_>>();
        tokio::task::spawn_blocking(move || {
            use parquet::arrow::{ProjectionMask, arrow_reader::ParquetRecordBatchReaderBuilder};
            let invalid = |error: String| {
                Self::invalid(
                    "result_selection_invalid",
                    &format!("序列元数据读取失败: {error}"),
                )
            };
            let builder = ParquetRecordBatchReaderBuilder::try_new(download.file)
                .map_err(|error| invalid(error.to_string()))?;
            let physical_rows = usize::try_from(builder.metadata().file_metadata().num_rows())
                .map_err(|_| sequence_budget_error())?;
            if physical_rows > max_rows || physical_rows != declared_rows {
                return Err(sequence_budget_error());
            }
            for column in &columns {
                builder
                    .schema()
                    .index_of(column)
                    .map_err(|error| invalid(error.to_string()))?;
            }
            // Bound decompression before the reader allocates values from compressed dictionary pages.
            let mut uncompressed_bytes = 0usize;
            for group in builder.metadata().row_groups() {
                for column in group.columns() {
                    if column
                        .column_path()
                        .parts()
                        .first()
                        .is_some_and(|name| columns.contains(name))
                    {
                        let bytes = usize::try_from(column.uncompressed_size())
                            .map_err(|_| sequence_budget_error())?;
                        uncompressed_bytes = uncompressed_bytes
                            .checked_add(bytes)
                            .filter(|total| *total <= MAX_SEQUENCE_METADATA_BYTES)
                            .ok_or_else(sequence_budget_error)?;
                    }
                }
            }
            let projection = ProjectionMask::columns(
                builder.parquet_schema(),
                columns.iter().map(String::as_str),
            );
            let reader = builder
                .with_projection(projection)
                .with_batch_size(16)
                .build()
                .map_err(|error| invalid(error.to_string()))?;
            let mut rows = Vec::new();
            let mut bytes = 0usize;
            let mut diagnostics = std::collections::BTreeMap::new();
            for batch in reader {
                let batch = batch.map_err(|error| invalid(error.to_string()))?;
                if rows
                    .len()
                    .checked_add(batch.num_rows())
                    .is_none_or(|count| count > max_rows || count > declared_rows)
                {
                    return Err(sequence_budget_error());
                }
                for row_index in 0..batch.num_rows() {
                    let row = batch
                        .schema()
                        .fields()
                        .iter()
                        .zip(batch.columns())
                        .map(|(field, array)| {
                            super::dataframe_reader::value(
                                array.as_ref(),
                                row_index,
                                &mut diagnostics,
                            )
                            .map(|value| (field.name().clone(), value))
                            .map_err(|error| invalid(error.to_string()))
                        })
                        .collect::<Result<serde_json::Map<_, _>, _>>()?;
                    add_sequence_json_bytes(&mut bytes, &row)?;
                    rows.push(row);
                }
            }
            if rows.len() != physical_rows {
                return Err(sequence_budget_error());
            }
            Ok(rows)
        })
        .await
        .map_err(|_| Self::invalid("result_selection_invalid", "序列元数据读取任务失败"))?
    }

    async fn sequence_selection(
        &self,
        user: &CurrentUser,
        facade: &FacadeContract,
        bindings: &[StudyInputBindingRecord],
    ) -> Result<Option<SequenceSelection>, StudyConfigurationError> {
        let Some((selector, stage_field)) = facade.result_constraints.iter().find_map(|rule| {
            if let ResultSelectionRule::OrderedStageSelection {
                selector,
                stage_field,
                ..
            } = rule
            {
                Some((selector, stage_field))
            } else {
                None
            }
        }) else {
            return Ok(None);
        };
        let (input_name, result_field) = selector
            .split_once('.')
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段结果选择器格式无效"))?;
        let request_input = facade
            .inputs
            .iter()
            .find(|input| input.id == input_name || input.alias == input_name)
            .filter(|input| input.kind == FacadeInputKind::Data)
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段结果选择器输入无效"))?;
        let plan_input = facade
            .inputs
            .iter()
            .find(|input| input.schema_ref == "sequence_inputs.sequence_plan")
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段计划输入缺失"))?;
        let raw_facade = self
            .snapshot
            .study_facades_json
            .get("facades")
            .and_then(Value::as_array)
            .and_then(|facades| {
                facades
                    .iter()
                    .find(|value| value.get("id").and_then(Value::as_str) == Some(&facade.id))
            })
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段目录元数据缺失"))?;
        let status_selector = raw_facade
            .pointer("/selectorContract/statusSelector")
            .and_then(Value::as_str)
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段状态选择器缺失"))?
            .to_string();
        let raw_results = raw_facade
            .get("results")
            .and_then(Value::as_array)
            .ok_or_else(|| Self::invalid("configuration_stale", "阶段结果元数据缺失"))?;
        validate_sequence_result_metadata(facade, raw_results, &status_selector)?;
        let public_names = raw_results
            .iter()
            .filter_map(|result| result.get("publicName").and_then(Value::as_str))
            .map(str::to_string)
            .collect::<BTreeSet<_>>();
        let mut stages = Vec::new();
        let mut stage_ids = BTreeSet::new();
        if let Some(resource_id) = bindings
            .iter()
            .find(|binding| binding.input_name == plan_input.id)
            .and_then(|binding| binding.resource_id.as_deref())
        {
            for row in self
                .input_rows(
                    user,
                    resource_id,
                    &[
                        stage_field,
                        "stage_id",
                        "kind",
                        "payload_family",
                        "result_bearing",
                    ],
                    MAX_SEQUENCE_PLAN_ROWS,
                )
                .await?
            {
                let index = row
                    .get(stage_field)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Self::invalid("result_selection_invalid", "阶段索引无效"))?;
                let id = row
                    .get("stage_id")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| Self::invalid("result_selection_invalid", "阶段 ID 无效"))?
                    .to_string();
                if stages
                    .last()
                    .is_some_and(|stage: &SequenceStage| stage.index >= index)
                    || !stage_ids.insert(id.clone())
                {
                    return Err(Self::invalid(
                        "result_selection_invalid",
                        "阶段索引和 ID 必须唯一且按源顺序排列",
                    ));
                }
                let kind = row
                    .get("kind")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Self::invalid("result_selection_invalid", "阶段类型无效"))?;
                let payload_family = row
                    .get("payload_family")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Self::invalid("result_selection_invalid", "阶段结果族无效"))?;
                let family = if raw_results
                    .iter()
                    .any(|result| result.get("stageFamily").and_then(Value::as_str) == Some(kind))
                {
                    kind
                } else {
                    payload_family
                };
                stages.push(SequenceStage {
                    index,
                    id,
                    family: family.to_string(),
                    bearing: row
                        .get("result_bearing")
                        .and_then(Value::as_bool)
                        .ok_or_else(|| {
                            Self::invalid("result_selection_invalid", "阶段结果标志无效")
                        })?,
                });
            }
        }
        let default_names = default_results(facade);
        let mut resolved = facade.clone();
        resolved.results.clear();
        let mut defaults = Vec::new();
        let mut option_bytes = 0usize;
        for stage in stages.iter().filter(|stage| stage.bearing) {
            let mut has_default = false;
            for result in &facade.results {
                let raw = raw_results
                    .iter()
                    .find(|raw| raw.get("name").and_then(Value::as_str) == Some(&result.name))
                    .ok_or_else(|| Self::invalid("configuration_stale", "阶段结果元数据不完整"))?;
                if raw.get("stageFamily").and_then(Value::as_str) != Some(&stage.family) {
                    continue;
                }
                let public = raw
                    .get("publicName")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty() && !name.contains(['.', ',']))
                    .ok_or_else(|| Self::invalid("configuration_stale", "阶段结果公开名称无效"))?;
                let template = raw
                    .get("selectorTemplate")
                    .and_then(Value::as_str)
                    .filter(|template| *template == format!("<index>.{public}"))
                    .ok_or_else(|| {
                        Self::invalid("configuration_stale", "阶段结果选择器模板无效")
                    })?;
                let name = template.replace("<index>", &stage.index.to_string());
                let mut instance = result.clone();
                instance.id = name.clone();
                instance.name = name.clone();
                instance.description = format!(
                    "{}；阶段 {}（{}），输出 stage_{}",
                    result.description,
                    stage.index,
                    stage.id,
                    name.replace('.', "_")
                );
                if resolved.results.len() >= MAX_SEQUENCE_RESULT_OPTIONS {
                    return Err(sequence_budget_error());
                }
                add_sequence_json_bytes(&mut option_bytes, &instance)?;
                resolved.results.push(instance);
                if default_names.contains(&result.name) {
                    if has_default {
                        return Err(Self::invalid("configuration_stale", "阶段默认结果不唯一"));
                    }
                    defaults.push(name);
                    has_default = true;
                }
            }
            if !has_default {
                return Err(Self::invalid(
                    "result_selection_invalid",
                    "阶段结果族没有目录默认结果",
                ));
            }
        }
        if !stages.is_empty()
            && let Some(status) = facade
                .results
                .iter()
                .find(|result| result.name == status_selector)
        {
            if resolved.results.len() >= MAX_SEQUENCE_RESULT_OPTIONS {
                return Err(sequence_budget_error());
            }
            add_sequence_json_bytes(&mut option_bytes, status)?;
            resolved.results.push(status.clone());
        }
        for rule in &mut resolved.result_constraints {
            if let ResultSelectionRule::DefaultResults { results } = rule {
                *results = defaults.clone();
            }
        }
        Ok(Some(SequenceSelection {
            facade: resolved,
            stages,
            defaults,
            request_input: request_input.clone(),
            result_field: result_field.into(),
            stage_field: stage_field.clone(),
            status_selector,
            public_names,
        }))
    }

    async fn effective_result_facade(
        &self,
        user: &CurrentUser,
        facade: &FacadeContract,
        bindings: &[StudyInputBindingRecord],
    ) -> Result<FacadeContract, StudyConfigurationError> {
        Ok(self
            .sequence_selection(user, facade, bindings)
            .await?
            .map(|selection| selection.facade)
            .unwrap_or_else(|| facade.clone()))
    }

    async fn initial_result_names(
        &self,
        user: &CurrentUser,
        facade: &FacadeContract,
        bindings: &[StudyInputBindingRecord],
    ) -> Result<Vec<String>, StudyConfigurationError> {
        let Some(selection) = self.sequence_selection(user, facade, bindings).await? else {
            return Ok(default_results(facade));
        };
        if selection.stages.is_empty() {
            return Ok(selection.defaults);
        }
        let Some(resource_id) = bindings
            .iter()
            .find(|binding| binding.input_name == selection.request_input.id)
            .and_then(|binding| binding.resource_id.as_deref())
        else {
            return Ok(selection.defaults);
        };
        let rows = self
            .input_rows(
                user,
                resource_id,
                &[&selection.stage_field, &selection.result_field],
                MAX_SEQUENCE_REQUEST_ROWS,
            )
            .await?;
        if rows.is_empty() {
            return Ok(selection.defaults);
        }
        let mut names = Vec::new();
        for row in rows {
            let index = row
                .get(&selection.stage_field)
                .and_then(Value::as_u64)
                .ok_or_else(|| Self::invalid("result_selection_invalid", "请求阶段索引无效"))?;
            let stage = selection
                .stages
                .iter()
                .find(|stage| stage.index == index)
                .ok_or_else(|| Self::invalid("result_selection_invalid", "请求引用未知阶段"))?;
            let result = row
                .get(&selection.result_field)
                .and_then(Value::as_str)
                .ok_or_else(|| Self::invalid("result_selection_invalid", "请求结果名称无效"))?;
            let public = result.trim().to_ascii_lowercase();
            let name = if public == selection.status_selector {
                selection.status_selector.clone()
            } else if selection
                .facade
                .results
                .iter()
                .any(|available| available.name == format!("{index}.{public}"))
            {
                format!("{index}.{public}")
            } else if result == stage.id && !selection.public_names.contains(&public) {
                selection
                    .defaults
                    .iter()
                    .find(|name| name.starts_with(&format!("{index}.")))
                    .ok_or_else(|| {
                        Self::invalid("result_selection_invalid", "请求阶段没有默认结果")
                    })?
                    .clone()
            } else {
                return Err(Self::invalid(
                    "result_selection_invalid",
                    "请求结果不属于当前阶段",
                ));
            };
            names.push(name);
        }
        let records = names
            .iter()
            .enumerate()
            .map(|(ordinal, name)| StudyResultSelectionRecord {
                configuration_id: 0,
                result_name: name.clone(),
                ordinal: ordinal as i32,
            })
            .collect::<Vec<_>>();
        validate_results(&selection.facade, &records)?;
        Ok(names)
    }
}

impl SequenceSelection {
    fn request_rows(&self, names: &[String]) -> Result<Value, StudyConfigurationError> {
        names
            .iter()
            .map(|name| {
                let (index, result) = if name == &self.status_selector {
                    (
                        self.stages
                            .first()
                            .ok_or_else(|| {
                                StudyConfigurationService::invalid(
                                    "result_selection_invalid",
                                    "阶段计划为空",
                                )
                            })?
                            .index,
                        name.as_str(),
                    )
                } else {
                    let (index, result) = name.split_once('.').ok_or_else(|| {
                        StudyConfigurationService::invalid(
                            "result_selection_invalid",
                            "结果缺少阶段索引",
                        )
                    })?;
                    (
                        index.parse::<u64>().map_err(|_| {
                            StudyConfigurationService::invalid(
                                "result_selection_invalid",
                                "结果阶段索引无效",
                            )
                        })?,
                        result,
                    )
                };
                let mut row = serde_json::Map::new();
                row.insert(self.stage_field.clone(), Value::from(index));
                row.insert(self.result_field.clone(), Value::from(result));
                Ok(Value::Object(row))
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array)
    }
}
