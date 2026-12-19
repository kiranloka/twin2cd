"use client";

import { useEffect, useMemo, useState } from "react";
import { Background, Controls, Position, ReactFlow, type Connection, type Edge, type Node } from "@xyflow/react";
import { parse, parseDocument } from "yaml";
import "@xyflow/react/dist/style.css";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Textarea } from "@/components/ui/textarea";
import { Input } from "@/components/ui/input";
import type { ValidateWorkflowResponse } from "@forge/types";
import type { ForgeProject } from "@/lib/forge-api";
import Link from "next/link";

const initialYaml = `version: "1"
name: build
triggers:
  - type: git_push
    branches: []
jobs:
  build:
    name: Build and test
    steps:
      - name: Check repository
        run: ls -la
`;

type JobGraph = { id: string; needs: string[] };
type SavedWorkflow = { workflow_id: string; name: string; yaml: string; version: number };

function readJobGraph(yaml: string): JobGraph[] {
  try {
    const document = parse(yaml);
    if (!document?.jobs || typeof document.jobs !== "object" || Array.isArray(document.jobs)) return [];
    return Object.entries(document.jobs).map(([id, value]) => {
      const job = value as { needs?: unknown } | null;
      return { id, needs: Array.isArray(job?.needs) ? job.needs.filter((item): item is string => typeof item === "string") : [] };
    });
  } catch {
    return [];
  }
}

function layoutGraph(jobs: JobGraph[]): { nodes: Node[]; edges: Edge[] } {
  const depths = new Map<string, number>();
  function depth(id: string, visiting = new Set<string>()): number {
    if (depths.has(id)) return depths.get(id)!;
    if (visiting.has(id)) return 0;
    const job = jobs.find((item) => item.id === id);
    if (!job) return 0;
    const next = new Set(visiting).add(id);
    const value = job.needs.length ? 1 + Math.max(...job.needs.map((need) => depth(need, next))) : 0;
    depths.set(id, value);
    return value;
  }
  const rows = new Map<number, number>();
  const nodes = jobs.map((job) => {
    const column = depth(job.id);
    const row = rows.get(column) ?? 0;
    rows.set(column, row + 1);
    return { id: job.id, position: { x: column * 220, y: row * 110 }, data: { label: job.id }, sourcePosition: Position.Right, targetPosition: Position.Left, deletable: false };
  });
  const edges = jobs.flatMap((job) => job.needs.filter((need) => jobs.some((item) => item.id === need)).map((need) => ({ id: `${need}-${job.id}`, source: need, target: job.id })));
  return { nodes, edges };
}

export function WorkflowEditor({ projects, initialProject, onboarding }: { projects: ForgeProject[] | null; initialProject?: string; onboarding: boolean }) {
  const [yaml, setYaml] = useState(initialYaml);
  const [result, setResult] = useState<ValidateWorkflowResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [requestError, setRequestError] = useState<string | null>(null);
  const [projectId, setProjectId] = useState(initialProject ?? "");
  const [saveMessage, setSaveMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [savedWorkflows, setSavedWorkflows] = useState<SavedWorkflow[]>([]);
  const [listError, setListError] = useState<string | null>(null);
  const [refreshList, setRefreshList] = useState(0);
  const [newJob, setNewJob] = useState("");
  const [graphError, setGraphError] = useState<string | null>(null);
  const [selectedJob, setSelectedJob] = useState<string | null>(null);
  const [jobName, setJobName] = useState("");
  const [stepName, setStepName] = useState("");
  const [stepCommand, setStepCommand] = useState("");
  const graph = useMemo(() => readJobGraph(yaml), [yaml]);
  const flow = useMemo(() => layoutGraph(graph), [graph]);

  function updateGraph(change: (document: ReturnType<typeof parseDocument>) => void) {
    const document = parseDocument(yaml);
    if (document.errors.length) { setGraphError("Fix the YAML errors before editing the graph."); return; }
    try {
      change(document);
      setYaml(document.toString());
      setResult(null);
      setSaveMessage(null);
      setGraphError(null);
    } catch {
      setGraphError("Could not update the workflow. Check the jobs in the YAML.");
    }
  }

  function addJob() {
    const id = newJob.trim();
    if (!/^[a-zA-Z][a-zA-Z0-9_-]*$/.test(id) || graph.some((job) => job.id === id)) {
      setGraphError("Enter a unique job ID using letters, numbers, underscores, or hyphens.");
      return;
    }
    updateGraph((document) => document.setIn(["jobs", id], { name: id, steps: [{ name: "Run command", run: "echo hello" }] }));
    setNewJob("");
  }

  function connectJobs(connection: Connection) {
    const { source, target } = connection;
    if (!source || !target || source === target) return;
    const targetJob = graph.find((job) => job.id === target);
    if (!targetJob || targetJob.needs.includes(source)) return;
    updateGraph((document) => document.setIn(["jobs", target, "needs"], [...targetJob.needs, source]));
  }

  function selectJob(id: string) {
    try {
      const job = parse(yaml)?.jobs?.[id];
      setSelectedJob(id);
      setJobName(typeof job?.name === "string" ? job.name : "");
      const step = Array.isArray(job?.steps) ? job.steps[0] : undefined;
      setStepName(typeof step?.name === "string" ? step.name : "");
      setStepCommand(typeof step?.run === "string" ? step.run : "");
    } catch { setGraphError("Fix the YAML errors before editing a job."); }
  }

  useEffect(() => {
    if (!projectId) return;
    const controller = new AbortController();
    fetch(`/api/forge/workflows?project_id=${encodeURIComponent(projectId)}`, { signal: controller.signal })
      .then((response) => { if (!response.ok) throw new Error(); return response.json() as Promise<SavedWorkflow[]>; })
      .then((items) => { setSavedWorkflows(items); setListError(null); })
      .catch(() => { if (!controller.signal.aborted) { setSavedWorkflows([]); setListError("Could not load saved workflows."); } });
    return () => controller.abort();
  }, [projectId, refreshList]);

  async function validate() {
    setLoading(true);
    setRequestError(null);
    setResult(null);
    try {
      const response = await fetch("/api/workflows/validate", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ yaml }),
      });
      if (!response.ok) throw new Error(`Validation request failed (${response.status})`);
      setResult((await response.json()) as ValidateWorkflowResponse);
    } catch (error) {
      setRequestError(error instanceof Error ? error.message : "Could not reach the Forge API");
    } finally {
      setLoading(false);
    }
  }

  async function save() {
    setSaving(true);
    setSaveMessage(null);
    try {
      const response = await fetch("/api/forge/workflows", {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ project_id: projectId, yaml }),
      });
      if (!response.ok) throw new Error(`Could not save workflow (${response.status}). Check project access and try again.`);
      const saved = await response.json() as { name: string; version: number };
      setSaveMessage(`Saved ${saved.name}, version ${saved.version}.`);
      setRefreshList((value) => value + 1);
    } catch (error) {
      setSaveMessage(error instanceof Error ? error.message : "Could not reach Forge.");
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="grid gap-6 xl:grid-cols-[minmax(0,1.15fr)_minmax(20rem,0.85fr)]">
      <Card>
        <CardHeader>
          <CardTitle>Forgefile.yaml</CardTitle>
          <CardDescription>Edit the workflow definition, then validate it with the controller.</CardDescription>
        </CardHeader>
        <CardContent className="space-y-4">
          {onboarding && <p className="text-sm text-muted-foreground">Project created. Review the starter workflow, validate it, and save it to your project.</p>}
          <label className="block space-y-2 text-sm font-medium">Project
            <select className="flex h-9 w-full rounded-md border bg-background px-3 text-sm" value={projectId} onChange={(event) => { setProjectId(event.target.value); setSavedWorkflows([]); setListError(null); setSaveMessage(null); }}>
              <option value="">Select a project</option>
              {projects?.map((project) => <option value={project.id} key={project.id}>{project.name} ({project.repository})</option>)}
            </select>
          </label>
          {projects === null && <p role="alert" className="text-sm text-destructive">Could not load projects. Check the Forge API connection.</p>}
          {listError && <p role="alert" className="text-sm text-destructive">{listError}</p>}
          {projectId && savedWorkflows.length > 0 && <label className="block space-y-2 text-sm font-medium">Open a saved workflow
            <select className="flex h-9 w-full rounded-md border bg-background px-3 text-sm" value="" onChange={(event) => {
              const workflow = savedWorkflows.find((item) => item.workflow_id === event.target.value);
              if (workflow && window.confirm("Replace the current editor contents with this saved workflow?")) { setYaml(workflow.yaml); setResult(null); setSaveMessage(null); setRequestError(null); }
            }}>
              <option value="">Choose a workflow</option>
              {savedWorkflows.map((workflow) => <option key={workflow.workflow_id} value={workflow.workflow_id}>{workflow.name} · version {workflow.version}</option>)}
            </select>
          </label>}
          <Textarea
            aria-label="Forgefile YAML"
            disabled={loading || saving}
            spellCheck={false}
            value={yaml}
            onChange={(event) => {
              setYaml(event.target.value);
              setResult(null);
              setRequestError(null);
              setSaveMessage(null);
            }}
            className="min-h-[28rem] resize-y rounded-lg bg-muted/40 font-mono text-xs leading-6"
          />
          <div className="flex flex-wrap items-center gap-3">
            <Button onClick={validate} disabled={loading}>
              {loading ? "Validating…" : "Validate workflow"}
            </Button>
            <Button onClick={save} disabled={!result?.valid || !projectId || saving}>{saving ? "Saving…" : "Save workflow"}</Button>
            <span className="text-xs text-muted-foreground">Validation runs through the Rust workflow compiler.</span>
          </div>
          <p className="text-xs text-muted-foreground">Saving a workflow with an existing name updates that workflow. The starter runs on pushes to all branches.</p>
          {result && (
            <Alert variant={result.valid ? "default" : "destructive"}>
              <AlertTitle>{result.valid ? "Workflow is valid" : "Workflow has errors"}</AlertTitle>
              <AlertDescription>
                {result.valid ? `${result.job_order.length} jobs compiled successfully.` : result.error}
              </AlertDescription>
            </Alert>
          )}
          {requestError && (
            <Alert variant="destructive">
              <AlertTitle>Could not validate</AlertTitle>
              <AlertDescription>{requestError}. Check that the Forge API is running and reachable.</AlertDescription>
            </Alert>
          )}
          {saveMessage && <div role="status" className="text-sm">{saveMessage} {saveMessage.startsWith("Saved ") && <span>Next, <Link className="underline" href="/runners">connect a runner</Link> and <Link className="underline" href="/integrations">configure the GitHub webhook</Link>.</span>}</div>}
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <div className="flex items-center justify-between gap-3">
            <CardTitle>Job graph</CardTitle>
            <Badge variant={result?.valid ? "default" : "secondary"}>{result?.valid ? "Validated" : "Live preview"}</Badge>
          </div>
          <CardDescription>Dependencies from the current YAML.</CardDescription>
        </CardHeader>
        <CardContent>
          {graph.length ? (
            <div className="h-[32rem] overflow-hidden rounded-lg border bg-muted/20" aria-label="Workflow dependency graph">
              <ReactFlow key={yaml} defaultNodes={flow.nodes} defaultEdges={flow.edges} fitView nodesConnectable={!loading && !saving} deleteKeyCode={loading || saving ? null : ["Backspace", "Delete"]} onConnect={connectJobs} onNodeClick={(_, node) => selectJob(node.id)} onEdgesDelete={(edges) => {
                updateGraph((document) => {
                  for (const edge of edges) {
                    const job = graph.find((item) => item.id === edge.target);
                    if (job) document.setIn(["jobs", job.id, "needs"], job.needs.filter((need) => !edges.some((item) => item.target === job.id && item.source === need)));
                  }
                });
              }}>
                <Background />
                <Controls />
              </ReactFlow>
            </div>
          ) : (
            <p className="rounded-lg border border-dashed p-6 text-sm text-muted-foreground">Add jobs under <code>jobs:</code> to see the graph preview.</p>
          )}
          <div className="mt-4 flex gap-2"><Input aria-label="New job ID" placeholder="New job ID" value={newJob} onChange={(event) => setNewJob(event.target.value)} /><Button type="button" onClick={addJob} disabled={loading || saving}>Add job</Button></div>
          {selectedJob && graph.some((job) => job.id === selectedJob) && <div className="mt-4 space-y-3 rounded-lg border p-4">
            <h3 className="font-medium">Edit {selectedJob}</h3>
            <label className="block space-y-1 text-sm">Job name<Input value={jobName} onChange={(event) => setJobName(event.target.value)} /></label>
            <label className="block space-y-1 text-sm">First step name<Input value={stepName} onChange={(event) => setStepName(event.target.value)} /></label>
            <label className="block space-y-1 text-sm">First step command<Textarea value={stepCommand} onChange={(event) => setStepCommand(event.target.value)} /></label>
            <Button type="button" disabled={loading || saving || !jobName.trim() || !stepName.trim() || !stepCommand.trim()} onClick={() => {
              let job;
              try { job = parse(yaml)?.jobs?.[selectedJob]; } catch { setGraphError("Fix the YAML errors before editing a job."); return; }
              if (!Array.isArray(job?.steps) || !job.steps[0] || job.steps[0].uses) { setGraphError("Edit this job’s first step in YAML because it is not a shell step."); return; }
              updateGraph((document) => { document.setIn(["jobs", selectedJob, "name"], jobName); document.setIn(["jobs", selectedJob, "steps", 0, "name"], stepName); document.setIn(["jobs", selectedJob, "steps", 0, "run"], stepCommand); });
            }}>Apply changes</Button>
          </div>}
          {graphError && <p role="alert" className="mt-2 text-sm text-destructive">{graphError}</p>}
          <p className="mt-3 text-xs text-muted-foreground">Select a job to edit its first shell step. Connect job handles to add a dependency. Select an edge and press Delete to remove it. Use YAML for additional steps.</p>
        </CardContent>
      </Card>
    </div>
  );
}
