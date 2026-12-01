import { test, expect } from './fixtures'

type Json = Record<string, unknown>

function study(revision: number, status: string, modelVersions: boolean): Json {
  return {
    id: 1, sessionId: 1, status, revision, templateCaseId: 'ieee34_one_microgrid', snapshotId: 'snap-1',
    intent: { text: 'IEEE34 接一个微电网' }, createdAtMs: 1, updatedAtMs: revision, confirmedAtMs: status === 'confirmed' ? revision : null,
    config: {
      engineKind: 'psa_helics', templateCaseId: 'ieee34_one_microgrid', snapshotId: 'snap-1',
      federates: [
        { federateId: 'dn', role: 'distribution', modelVersionId: modelVersions ? 7 : null, modelContentHash: modelVersions ? 'a'.repeat(64) : null },
        { federateId: 'mg1', role: 'microgrid', modelVersionId: modelVersions ? 7 : null, modelContentHash: modelVersions ? 'a'.repeat(64) : null },
      ],
      dataBindings: [], structs: [{ inputName: 'study.time', schemaRef: 'psa-helics.input.study_time/1', values: { study: 'qsts', step_s: 60, end_s: 3600 } }],
      pccs: [{ pccId: 'mg1', fromFederate: 'dn', toFederate: 'mg1', distributionBus: 'dn/824', microgridBus: 'mg1/650', zbR: 0.01, zbX: 0.03 }],
      resultSelection: ['bus_voltage', 'pcc_exchange', 'coupling_status', 'event', 'summary'],
    },
    validationErrors: [],
  }
}

function run(status: string, datasets: Json[] = []): Json {
  return {
    id: 9, sessionId: 1, studyId: 1, studyRevision: 3, clientRunId: 'browser-run', status, stage: status,
    helicsSnapshotId: 'snap-1', configSha256: 'b'.repeat(64), createdAtMs: 1, startedAtMs: 1,
    finishedAtMs: status === 'succeeded' ? 2 : null, error: null, datasets,
  }
}

const dataset = {
  name: 'bus_voltage', fileName: 'bus_voltage.parquet', schema: [{ name: 'tick', dtype: 'UInt64', nullable: false }],
  schemaHash: 'c'.repeat(64), rowCount: 1, sizeBytes: 100, sha256: 'd'.repeat(64),
}

test('HELICS workbench selects models, edits PCC, confirms, runs and previews results', async ({ appPage }) => {
  const { page } = await appPage({ subject: 'alice@example.com' })
  let current = study(1, 'draft', false)
  let runs: Json[] = []
  await page.route('**/api/cosim-studies/templates', route => route.fulfill({
    contentType: 'application/json',
    body: JSON.stringify([{ caseId: 'ieee34_one_microgrid', study: 'qsts', variant: 'one_mg', networks: ['dn', 'mg1'], microgrids: ['mg1'], tickCount: 61, stepS: 60, pccDefaults: [{ microgrid: 'mg1', distributionBus: 'dn/824', microgridBus: 'mg1/650', zbR: 0.01, zbX: 0.03 }] }]),
  }))
  await page.route('**/api/sessions/*/versions', route => route.fulfill({
    contentType: 'application/json',
    body: JSON.stringify({ versions: [{ id: '7', workspaceId: '1', contentHash: 'a'.repeat(64), description: '版本 7', sourceSummary: {}, engineContractVersion: 'v1', tables: [], createdAt: 'now' }] }),
  }))
  await page.route('**/api/sessions/*/data-resources**', route => route.fulfill({
    contentType: 'application/json', body: JSON.stringify({ resources: [], nextCursor: null }),
  }))
  await page.route('**/api/cosim-studies?**', route => route.fulfill({ contentType: 'application/json', body: 'null' }))
  await page.route('**/api/cosim-studies', route => route.fulfill({ contentType: 'application/json', body: JSON.stringify(current) }))
  await page.route('**/api/cosim-studies/1/runs', async route => {
    if (route.request().method() === 'POST') {
      runs = [run('queued')]
      return route.fulfill({ contentType: 'application/json', body: JSON.stringify(runs[0]) })
    }
    return route.fulfill({ contentType: 'application/json', body: JSON.stringify(runs) })
  })
  await page.route('**/api/cosim-studies/1', async route => {
    if (route.request().method() === 'PUT') {
      current = study(2, 'ready_to_confirm', true)
      return route.fulfill({ contentType: 'application/json', body: JSON.stringify(current) })
    }
    return route.fulfill({ contentType: 'application/json', body: JSON.stringify(current) })
  })
  await page.route('**/api/cosim-studies/1/confirm', route => {
    current = study(3, 'confirmed', true)
    route.fulfill({ contentType: 'application/json', body: JSON.stringify(current) })
  })
  await page.route('**/api/cosim-runs/9/datasets/bus_voltage/rows**', route => route.fulfill({
    contentType: 'application/json',
    body: JSON.stringify({ columns: ['tick', 'v_mag_v'], rows: [[0, 24000]], offset: 0, nextOffset: null }),
  }))

  await page.goto('/')
  await page.getByRole('button', { name: '联合仿真' }).click()
  await expect(page.getByRole('dialog', { name: '联合仿真研究' })).toBeVisible()
  await expect(page.getByLabel('选择已发布 QSTS 模板')).toHaveValue('ieee34_one_microgrid')
  await page.getByRole('button', { name: '创建研究配置' }).click()
  await page.getByLabel('dn模型版本').selectOption('7')
  await page.getByLabel('mg1模型版本').selectOption('7')
  await page.getByLabel('mg1配网母线').fill('dn/834')
  await page.getByRole('button', { name: '保存' }).click()
  await expect(page.getByText(/ready_to_confirm · r2/)).toBeVisible()
  await page.getByRole('button', { name: '确认冻结' }).click()
  await expect(page.getByText(/confirmed · r3/)).toBeVisible()
  await expect(page.getByText('运行与结果')).toBeVisible()
  await page.getByRole('button', { name: '启动联合仿真' }).click()
  await expect(page.getByText('queued · queued')).toBeVisible()
  runs = [run('succeeded', [dataset])]
  await expect(page.getByText('bus_voltage')).toBeVisible({ timeout: 10_000 })
  await page.getByRole('button', { name: '查看' }).click()
  await expect(page.getByText('v_mag_v')).toBeVisible()
  await expect(page.getByText('24000')).toBeVisible()
})
