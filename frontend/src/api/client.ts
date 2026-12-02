import type {
  AnalysisRun, DatasetMetadata, DatasetPage, ExampleDetail, ExampleTreeNode,
  ChartCapabilities, ChartConfig, ChartModel, ChartViewMetadata, ChartViewPage,
  CreateChartViewRequest, CreateChartViewResponse, DeleteChartViewResponse,
  CandidateDecision, DataResourceDeletionPreview, DataResourcePage, DataResourceRows, DataResourceView,
  DeletedDataResource, HistoryHit, Message, MessagePage, ModelVersion, ParseSettings, ReplacementAction,
  ManagedWorkflowView, RetryPreviewView, RunComparison, RunDeletionPreview, ScriptDetail,
  StudyConfigurationView, StudyStructUpdate, StructuredReplacementPreview, StructuredReplacementRequest,
  UploadBatchView, UploadConfirmation, ColumnMapping,
  ModelDataFrameMetadata, ModelDataFramePage, ModelDataFrameSource, ScriptSummary, Session,
  SessionDeletionPreview, SimulationRun, StorageUsage, User, VersionDeletionPreview, Workspace,
} from '../types'
import { emitAuthenticationRequired } from '../state/auth'
import { normalizeApiBasePath } from '../../config/api-config'

export const apiUrl = (path: string) => `${normalizeApiBasePath(import.meta.env.VITE_API_BASE_PATH)}${path.slice(4)}`

export class ApiError extends Error {
  constructor(public status:number, message:string, public code?:string, public details?:unknown) {
    super(message); this.name='ApiError'
  }
}
async function errorFrom(res:Response) {
  try {
    const body=await res.json() as {error?:string;code?:string;details?:unknown}
    return new ApiError(res.status,body.error??`请求失败（${res.status}）`,body.code,body.details)
  } catch { return new ApiError(res.status,`请求失败（${res.status}）`) }
}
async function checkedFetch(url:string,init:RequestInit={},reportAuthentication=true):Promise<Response>{
  const headers=new Headers(init.headers)
  if(init.body!==undefined&&!(init.body instanceof FormData)&&!headers.has('Content-Type')) headers.set('Content-Type','application/json')
  const res=await fetch(apiUrl(url),{...init,headers})
  if(!res.ok) {
    const error=await errorFrom(res)
    if(reportAuthentication&&res.status===401) emitAuthenticationRequired()
    throw error
  }
  return res
}
export async function request<T>(url:string,init:RequestInit={},parse:(r:Response)=>Promise<T>=(r)=>r.json() as Promise<T>,reportAuthentication=true):Promise<T>{
  const res=await checkedFetch(url,init,reportAuthentication)
  return parse(res)
}
async function download(url:string,fallbackFilename:string,signal?:AbortSignal):Promise<{blob:Blob;filename:string}>{
  const res=await checkedFetch(url,{signal})
  const disposition=res.headers.get('content-disposition')??''
  const filename=disposition.match(/filename="?([^";]+)"?/i)?.[1]??fallbackFilename
  return{blob:await res.blob(),filename}
}
const params=(values:Record<string,string|number|undefined|null>)=>{
  const p=new URLSearchParams()
  Object.entries(values).forEach(([k,v])=>{if(v!==undefined&&v!==null&&v!=='')p.set(k,String(v))})
  const value=p.toString(); return value?`?${value}`:''
}
export const login=(id:string,password:string)=>request<{user:User}>('/api/auth/login',{method:'POST',body:JSON.stringify({id,password})},(r)=>r.json() as Promise<{user:User}>,false)
export const logout=()=>request<void>('/api/auth/logout',{method:'POST'},async()=>undefined,false)
export const getCurrentUser=()=>request<User>('/api/me')
export const listSessions=async()=>(await request<{sessions:Session[]}>('/api/sessions')).sessions
export const createSession=(title='')=>request<Session>('/api/sessions',{method:'POST',body:JSON.stringify({title})})
export const renameSession=(id:string,title:string)=>request<Session>(`/api/sessions/${id}`,{method:'PATCH',body:JSON.stringify({title})})
export const previewSessionDeletion=async(id:string)=>request<SessionDeletionPreview>(`/api/sessions/${id}/deletion-preview`,{method:'POST'})
export const deleteSession=async(id:string,impactToken:string)=>request<void>(`/api/sessions/${id}${params({impactToken})}`,{method:'DELETE'},async()=>undefined)
export const listMessages=(id:string,q:{beforeId?:string;aroundId?:string;limit?:number}={})=>
  request<MessagePage<Message>>(`/api/sessions/${id}/messages${params(q)}`)
export const postMessage=async(id:string,message:string)=>request<{ok:boolean;sessionTitle:string}>(`/api/sessions/${id}/messages`,{method:'POST',body:JSON.stringify({message})})
const uploadForm=(clientBatchId:string,files:{id:string;file:File;relativePath?:string}[])=>{
  const form=new FormData(); form.append('clientBatchId',clientBatchId)
  const paths:Record<string,string>={}
  files.forEach(({id,file,relativePath})=>{form.append(`file.${id}`,file);if(relativePath)paths[id]=relativePath})
  form.append('relativePaths',JSON.stringify(paths))
  return form
}
export async function uploadBatchFiles(sessionId:string,clientBatchId:string,files:{id:string;file:File;relativePath?:string}[]) {
  return (await request<{uploadBatch:UploadBatchView}>(`/api/sessions/${sessionId}/upload-batches`,{method:'POST',body:uploadForm(clientBatchId,files)})).uploadBatch
}
export const getUploadBatch=async(id:string)=>(await request<{uploadBatch:UploadBatchView}>(`/api/upload-batches/${id}`)).uploadBatch
export const updateUploadParseSettings=async(id:string,settings:ParseSettings)=>(await request<{uploadBatch:UploadBatchView}>(`/api/upload-batches/${id}/parse-settings`,{method:'PUT',body:JSON.stringify(settings)})).uploadBatch
export const updateUploadCandidates=async(id:string,decisions:CandidateDecision[])=>(await request<{uploadBatch:UploadBatchView}>(`/api/upload-batches/${id}/candidates`,{method:'PUT',body:JSON.stringify({decisions})})).uploadBatch
export const confirmUploadBatch=async(id:string,body:{decisions:CandidateDecision[];replacementAction?:ReplacementAction|null;expectedDraft?:{id:number;revision:number}|null;clientOperationId:string})=>(await request<{uploadConfirmation:UploadConfirmation}>(`/api/upload-batches/${id}/confirm`,{method:'POST',body:JSON.stringify(body)})).uploadConfirmation
export const discardUploadBatch=(id:string)=>request<void>(`/api/upload-batches/${id}`,{method:'DELETE'},async()=>undefined)
export async function uploadScript(sessionId:string,file:File){const form=new FormData();form.append('file',file);return request<{script:ScriptSummary}>(`/api/sessions/${sessionId}/scripts`,{method:'POST',body:form})}
export const createScriptText=(sessionId:string,body:{name:string;content:string})=>request<{script:ScriptSummary}>(`/api/sessions/${sessionId}/scripts/text`,{method:'POST',body:JSON.stringify(body)})
export const listScripts=async(sessionId:string)=>(await request<{scripts:ScriptSummary[]}>(`/api/sessions/${sessionId}/scripts`)).scripts
export const getScript=async(id:string)=>(await request<{script:ScriptDetail}>(`/api/scripts/${id}`)).script
export const getStudyConfiguration=(id:string)=>request<StudyConfigurationView>(`/api/study-configurations/${id}`)
export const selectStudyFacade=(id:string,expectedRevision:number,facadeId:string)=>request<StudyConfigurationView>(`/api/study-configurations/${id}/facade`,{method:'PUT',body:JSON.stringify({expectedRevision,facadeId})})
export const bindStudyResource=(id:string,inputId:string,expectedRevision:number,resourceId:string|null)=>request<StudyConfigurationView>(`/api/study-configurations/${id}/bindings/${encodeURIComponent(inputId)}`,{method:'PUT',body:JSON.stringify({expectedRevision,resourceId})})
export const mapStudyResource=(id:string,inputId:string,body:{expectedRevision:number;sourceResourceId:string;displayName:string;alias:string;mappings:ColumnMapping[]})=>request<StudyConfigurationView>(`/api/study-configurations/${id}/bindings/${encodeURIComponent(inputId)}/mapping`,{method:'POST',body:JSON.stringify(body)})
export const updateStudyStruct=(id:string,inputId:string,body:StudyStructUpdate)=>request<StudyConfigurationView>(`/api/study-configurations/${id}/structs/${encodeURIComponent(inputId)}`,{method:'PUT',body:JSON.stringify(body)})
export const selectStudyResults=(id:string,expectedRevision:number,results:string[])=>request<StudyConfigurationView>(`/api/study-configurations/${id}/results`,{method:'PUT',body:JSON.stringify({expectedRevision,results})})
export const cancelStudyConfiguration=(id:string,expectedRevision:number)=>request<StudyConfigurationView>(`/api/study-configurations/${id}${params({expectedRevision})}`,{method:'DELETE'})
export const confirmStudyConfiguration=(id:string,expectedRevision:number,clientOperationId:string)=>request<ManagedWorkflowView>(`/api/study-configurations/${id}/confirm`,{method:'POST',body:JSON.stringify({expectedRevision,clientOperationId})})
export const getManagedWorkflow=(id:string)=>request<ManagedWorkflowView>(`/api/workflows/${id}`)
export const cancelManagedWorkflow=(id:string)=>request<ManagedWorkflowView>(`/api/workflows/${id}/cancel`,{method:'POST'})
export const getWorkspace=(id:string)=>request<Workspace>(`/api/sessions/${id}/workspace`)
export const listVersions=async(id:string)=>(await request<{versions:ModelVersion[]}>(`/api/sessions/${id}/versions`)).versions
export const publishDraft=(sessionId:string,draft:{id:string;revision:number},clientPublishId:string,description?:string)=>request<{version:ModelVersion;deduplicated:boolean;replayed:boolean}>(`/api/sessions/${sessionId}/versions`,{method:'POST',body:JSON.stringify({expectedDraftId:Number(draft.id),expectedDraftRevision:draft.revision,clientPublishId,description})})
export const activateVersion=(id:string,draft:{id:string;revision:number}|null,discardDraft=false)=>request<Workspace>(`/api/versions/${id}/activate`,{method:'POST',body:JSON.stringify({discardDraft,expectedDraft:draft?{id:Number(draft.id),revision:draft.revision}:null})})
export const previewVersionDeletion=(id:string)=>request<VersionDeletionPreview>(`/api/versions/${id}/deletion-preview`,{method:'POST'})
export const deleteVersion=(id:string,impactToken:string)=>request<void>(`/api/versions/${id}${params({impactToken})}`,{method:'DELETE'},async()=>undefined)
export const listExamples=(filters:{query?:string;studyType?:string}={})=>
  request<{engineResourceSnapshot:string;tree:ExampleTreeNode[]}>(`/api/examples${params(filters)}`)
export const getExample=(id:string)=>request<ExampleDetail>(`/api/examples/${id}`)
export const applyExample=(sessionId:string,exampleId:string,engineResourceSnapshot:string,clientBatchId:string)=>request<{ok:boolean;uploadBatch:UploadBatchView}>(`/api/sessions/${sessionId}/draft/example`,{method:'POST',body:JSON.stringify({exampleId,engineResourceSnapshot,clientBatchId})})
export const listDataResources=(sessionId:string,q:{cursor?:string;limit?:number}={})=>request<DataResourcePage>(`/api/sessions/${sessionId}/data-resources${params(q)}`)
export const getDataResource=(id:string,signal?:AbortSignal)=>request<DataResourceView>(`/api/data-resources/${id}`,{signal})
export const getDataResourceRows=(id:string,q:{cursor?:string;limit?:number;columns?:string}={},signal?:AbortSignal)=>request<DataResourceRows>(`/api/data-resources/${id}/rows${params(q)}`,{signal})
export const previewDataResourceDeletion=(id:string)=>request<DataResourceDeletionPreview>(`/api/data-resources/${id}/deletion-preview`,{method:'POST'})
export const deleteDataResource=(id:string,impactToken:string)=>request<DeletedDataResource>(`/api/data-resources/${id}${params({impactToken})}`,{method:'DELETE'})
export const previewStructuredReplacement=(id:string,body:StructuredReplacementRequest)=>request<StructuredReplacementPreview>(`/api/data-resources/${id}/structured-replacement-previews`,{method:'POST',body:JSON.stringify(body)})
export const confirmStructuredReplacement=(previewToken:string,action:ReplacementAction)=>request<{resource:DataResourceView|null}>(`/api/data-resource-replacement-previews/${previewToken}/confirm`,{method:'POST',body:JSON.stringify({action})})
export async function uploadReplacementFiles(resourceId:string,clientBatchId:string,files:{id:string;file:File;relativePath?:string}[]) {
  return (await request<{uploadBatch:UploadBatchView}>(`/api/data-resources/${resourceId}/replacement-batches`,{method:'POST',body:uploadForm(clientBatchId,files)})).uploadBatch
}
export const searchHistory=async(query:string)=>(await request<{items:HistoryHit[]}>(`/api/history/search${params({query})}`)).items
export const listRuns=async(sessionId:string)=>(await request<{runs:SimulationRun[]}>(`/api/sessions/${sessionId}/runs`)).runs
export const getRun=(id:string)=>request<SimulationRun>(`/api/runs/${id}`)
export const cancelRun=(id:string)=>request<SimulationRun>(`/api/runs/${id}/cancel`,{method:'POST'})
export const previewRunDeletion=(id:string)=>request<RunDeletionPreview>(`/api/runs/${id}/deletion-preview`,{method:'POST'})
export const deleteRun=(id:string,impactToken:string)=>request<void>(`/api/runs/${id}${params({impactToken})}`,{method:'DELETE'},async()=>undefined)
export const listRunDatasets=async(id:string)=>(await request<{datasets:DatasetMetadata[]}>(`/api/runs/${id}/datasets`)).datasets
export const createRun=(scriptId:string,clientRunId:string)=>request<{run:SimulationRun;replayed:boolean}>(`/api/scripts/${scriptId}/runs`,{method:'POST',body:JSON.stringify({clientRunId})})
export const getDataset=(id:string)=>request<DatasetMetadata>(`/api/datasets/${id}`)
export const getDatasetRows=(id:string,q:{cursor?:string;limit?:number;columns?:string}={})=>request<DatasetPage>(`/api/datasets/${id}/rows${params(q)}`)
export const getChartCapabilities=(datasetId:string,signal?:AbortSignal)=>request<ChartCapabilities>(`/api/datasets/${datasetId}/chart-capabilities`,{signal})
export const previewChart=(datasetId:string,config:ChartConfig,signal?:AbortSignal)=>request<ChartModel>(`/api/datasets/${datasetId}/chart-previews`,{method:'POST',body:JSON.stringify({config}),signal})
export const createChartView=(datasetId:string,body:CreateChartViewRequest)=>request<CreateChartViewResponse>(`/api/datasets/${datasetId}/views`,{method:'POST',body:JSON.stringify(body)})
export const getChartView=(id:string,signal?:AbortSignal)=>request<ChartViewMetadata>(`/api/dataset-views/${id}`,{signal})
export const getChartViewData=(id:string,signal?:AbortSignal)=>request<ChartModel>(`/api/dataset-views/${id}/data`,{signal})
export const listChartViews=(sessionId:string,q:{cursor?:string;limit?:number}={})=>request<ChartViewPage>(`/api/sessions/${sessionId}/dataset-views${params(q)}`)
export const deleteChartView=(id:string)=>request<DeleteChartViewResponse>(`/api/dataset-views/${id}`,{method:'DELETE'})
export const getAnalysis=(id:string,signal?:AbortSignal)=>request<AnalysisRun>(`/api/analysis-runs/${id}`,{signal})
export const getComparison=(id:string,signal?:AbortSignal)=>request<RunComparison>(`/api/run-comparisons/${id}`,{signal})
export const deleteDataset=(id:string)=>request<{datasetId:string;tombstone:unknown}>(`/api/datasets/${id}`,{method:'DELETE'})
export const getStorageUsage=()=>request<StorageUsage>('/api/storage-usage')
export const previewScriptRetry=(scriptId:string,clientRetryId:string)=>request<RetryPreviewView>(`/api/scripts/${scriptId}/retry-previews`,{method:'POST',body:JSON.stringify({clientRetryId})})
export const confirmScriptRetry=(previewId:string,confirmed=true)=>request<ManagedWorkflowView>(`/api/retry-previews/${previewId}/confirm`,{method:'POST',body:JSON.stringify({confirmed})})
export const datasetDownloadUrl=(id:string)=>apiUrl(`/api/datasets/${id}/download`)
export async function downloadDataResource(id:string,kind:'normalized'|'original',name='data-resource',signal?:AbortSignal){
  const fallback=kind==='normalized'?(name.toLowerCase().endsWith('.zip')?name:`${name}.parquet`):name
  return download(`/api/data-resources/${id}/download${params({kind})}`,fallback,signal)
}

const modelDataFramePath = (source:ModelDataFrameSource, suffix='') => {
  const draft = source.kind === 'model-draft'
  const base = draft ? `/api/draft-dataframes/${source.dataframeId}` : `/api/model-dataframes/${source.dataframeId}`
  return `${base}${suffix}`
}
const modelDraftQuery = (source:ModelDataFrameSource) => source.kind === 'model-draft'
  ? { draftId: source.draftId, expectedDraftRevision: source.revision }
  : {}

export const getModelDataFrame = (
  source:ModelDataFrameSource,
  signal?:AbortSignal,
) => request<ModelDataFrameMetadata>(
  `${modelDataFramePath(source)}${params(modelDraftQuery(source))}`,
  { signal },
)

export const getModelDataFrameRows = (
  source:ModelDataFrameSource,
  query:{cursor?:string;limit?:number;columns?:string}={},
  signal?:AbortSignal,
) => request<ModelDataFramePage>(
  `${modelDataFramePath(source, '/rows')}${params({ ...modelDraftQuery(source), ...query })}`,
  { signal },
)

export async function downloadModelDataFrame(source:ModelDataFrameSource, signal?:AbortSignal) {
  const url = `${modelDataFramePath(source, '/download')}${params(modelDraftQuery(source))}`
  return download(url, `${source.tableName}.parquet`, signal)
}

export const listCosimTemplates=()=>request<import('../types').CosimTemplate[]>('/api/cosim-studies/templates')
export const createCosimStudy=(sessionId:string,templateCaseId:string,intent:unknown)=>request<import('../types').CosimStudyView>('/api/cosim-studies',{method:'POST',body:JSON.stringify({sessionId:Number(sessionId),templateCaseId,intent})})
export const getCosimStudy=(id:number)=>request<import('../types').CosimStudyView>(`/api/cosim-studies/${id}`)
export const getLatestCosimStudy=(sessionId:string)=>request<import('../types').CosimStudyView|null>(`/api/cosim-studies?sessionId=${encodeURIComponent(sessionId)}`)
export const updateCosimStudy=(id:number,expectedRevision:number,config:import('../types').CosimStudyConfig)=>request<import('../types').CosimStudyView>(`/api/cosim-studies/${id}`,{method:'PUT',body:JSON.stringify({expectedRevision,config})})
export const confirmCosimStudy=(id:number,expectedRevision:number)=>request<import('../types').CosimStudyView>(`/api/cosim-studies/${id}/confirm`,{method:'POST',body:JSON.stringify({expectedRevision})})
export const cancelCosimStudy=(id:number,expectedRevision:number)=>request<void>(`/api/cosim-studies/${id}?expectedRevision=${expectedRevision}`,{method:'DELETE'},async()=>undefined)

export const startCosimRun=(studyId:number,clientRunId:string)=>request<import('../types').CosimRunView>(`/api/cosim-studies/${studyId}/runs`,{method:'POST',body:JSON.stringify({clientRunId})})
export const listCosimRuns=(studyId:number)=>request<import('../types').CosimRunView[]>(`/api/cosim-studies/${studyId}/runs`)
export const getCosimRun=(id:number)=>request<import('../types').CosimRunView>(`/api/cosim-runs/${id}`)
export const cancelCosimRun=(id:number)=>request<void>(`/api/cosim-runs/${id}/cancel`,{method:'POST'},async()=>undefined)
export const previewCosimRunDeletion=(id:number)=>request<import('../types').CosimRunDeletionPreview>(`/api/cosim-runs/${id}/deletion-preview`,{method:'POST'})
export const deleteCosimRun=(id:number,impactToken:string)=>request<void>(`/api/cosim-runs/${id}${params({impactToken})}`,{method:'DELETE'},async()=>undefined)
export const cosimRunRows=(id:number,name:string,offset=0,limit=100)=>request<import('../types').CosimDatasetPage>(`/api/cosim-runs/${id}/datasets/${encodeURIComponent(name)}/rows?offset=${offset}&limit=${limit}`)
export const cosimRunDownloadUrl=(id:number,name:string)=>`/api/cosim-runs/${id}/datasets/${encodeURIComponent(name)}/download`

export const listCosimStudies=(sessionId:string,offset=0,limit=20)=>request<import('../types').CosimStudyPage>(`/api/cosim-studies/history?sessionId=${encodeURIComponent(sessionId)}&offset=${offset}&limit=${limit}`)
