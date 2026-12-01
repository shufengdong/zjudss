export const VISUALIZATION_KINDS = ['line','bar','scatter','heatmap','boxplot','histogram'] as const
export type VisualizationKind = (typeof VISUALIZATION_KINDS)[number]
export interface ResultColumn { name:string; dtype:string; nullable:boolean; unit?:string|null }
export interface DatasetView {
  id:string; name:string; kind:VisualizationKind; createdAt:number
}
interface DatasetLineageBase {
  name:string; schema:unknown; schemaHash:string; contentHash:string; producer:unknown
  deleted:boolean; tombstone?:unknown
}
export type DatasetLineage =
  | DatasetLineageBase & {sourceKind:'dataset';sourceDatasetId:string;sourceResourceId:null;modelVersionId:null;modelDataframeId:null}
  | DatasetLineageBase & {sourceKind:'data_resource';sourceDatasetId:null;sourceResourceId:string;modelVersionId:null;modelDataframeId:null}
  | DatasetLineageBase & {sourceKind:'active_model';sourceDatasetId:null;sourceResourceId:null;modelVersionId:string;modelDataframeId:string}
export interface DatasetMetadata {
  id:string; runId:string|null; analysisRunId:string|null; cosimRunId?:string|null; name:string; rowCount:number
  sizeBytes:number; columns:ResultColumn[]; views:DatasetView[];schemaHash:string
  lineage:DatasetLineage[]
}
export interface DatasetPage {
  datasetId:string; columns:string[]; rows:unknown[][]; nextCursor:string|null; diagnostics:Record<string,number>
}
export interface ResultOutputRef {
  datasetId:string; name:string; rowCount:number; columns:ResultColumn[]; previewRows?:unknown[][]
  previewTruncated:boolean; views:DatasetView[]
}
