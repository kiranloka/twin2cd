"use client";

import { useEffect, useState, type FormEvent } from "react";
import type { ForgeProject } from "@/lib/forge-api";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

type Secret = { name: string; updated_at: number };
export function SecretManager({ projects }: { projects: ForgeProject[] | null }) {
  const [project, setProject] = useState("");
  const [secrets, setSecrets] = useState<Secret[]>([]);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (!project) return;
    const controller = new AbortController();
    fetch(`/api/forge/project-secrets?project_id=${encodeURIComponent(project)}`, { signal: controller.signal })
      .then((response) => { if (!response.ok) throw new Error("Could not load secrets. Check your project access."); return response.json() as Promise<Secret[]>; })
      .then((items) => { setSecrets(items); setError(""); })
      .catch((err) => { if (!controller.signal.aborted) setError(err.message); });
    return () => controller.abort();
  }, [project, revision]);
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault(); setBusy(true); setError(""); setMessage("");
    try {
      const response = await fetch("/api/forge/project-secrets", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ project_id: project, name, value }) });
      if (!response.ok) throw new Error(response.status === 503 ? "Secret storage is not configured on the server." : `Could not save secret (${response.status}).`);
      setValue(""); setName(""); setMessage("Secret saved."); setRevision((n) => n + 1);
    } catch (err) { setError(err instanceof Error ? err.message : "Could not reach Forge."); } finally { setBusy(false); }
  }
  async function remove(secret: string) {
    if (!window.confirm(`Delete ${secret}? Workflows using it may fail.`)) return;
    setBusy(true); setError(""); setMessage("");
    try {
      const response = await fetch(`/api/forge/project-secrets/${encodeURIComponent(secret)}?project_id=${encodeURIComponent(project)}`, { method: "DELETE" });
      if (!response.ok) throw new Error(`Could not delete secret (${response.status}).`);
      setMessage("Secret deleted."); setRevision((n) => n + 1);
    } catch (err) { setError(err instanceof Error ? err.message : "Could not reach Forge."); } finally { setBusy(false); }
  }
  return <Card className="max-w-3xl"><CardHeader><CardTitle>Project secrets</CardTitle><CardDescription>Values are encrypted and cannot be viewed after saving. Use single-line values and reference them as <code>{"${{ secrets.NAME }}"}</code> in a workflow.</CardDescription></CardHeader><CardContent className="space-y-5">
    <div className="space-y-2"><Label htmlFor="secret-project">Project</Label><select id="secret-project" className="flex h-9 w-full rounded-md border bg-background px-3 text-sm" value={project} disabled={busy} onChange={(event) => { setProject(event.target.value); setSecrets([]); setValue(""); setMessage(""); setError(""); }}><option value="">Select a project</option>{projects?.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}</select></div>
    {projects === null && <p role="alert" className="text-sm text-destructive">Could not load projects.</p>}
    {project && <><form onSubmit={save} className="grid gap-3 sm:grid-cols-2"><div className="space-y-2"><Label htmlFor="secret-name">Name</Label><Input id="secret-name" required pattern="[A-Z0-9_]+" maxLength={128} value={name} onChange={(event) => setName(event.target.value)} placeholder="DEPLOY_TOKEN" /></div><div className="space-y-2"><Label htmlFor="secret-value">Value</Label><Input id="secret-value" type="password" autoComplete="new-password" required value={value} onChange={(event) => setValue(event.target.value)} /></div><Button className="sm:col-span-2 sm:justify-self-start" type="submit" disabled={busy}>{busy ? "Saving…" : "Save secret"}</Button></form>
      <div className="space-y-2"><h3 className="font-medium">Saved secrets</h3>{secrets.length === 0 ? <p className="text-sm text-muted-foreground">No secrets saved.</p> : <ul className="space-y-2">{secrets.map((secret) => <li key={secret.name} className="flex items-center justify-between gap-3 rounded-md border p-3"><div><p className="font-mono text-sm">{secret.name}</p><p className="text-xs text-muted-foreground">Updated {new Date(secret.updated_at * 1000).toLocaleString()}</p></div><Button variant="outline" type="button" disabled={busy} onClick={() => remove(secret.name)}>Delete</Button></li>)}</ul>}</div></>}
    {error && <p role="alert" className="text-sm text-destructive">{error}</p>}{message && <p role="status" className="text-sm">{message}</p>}
  </CardContent></Card>;
}
