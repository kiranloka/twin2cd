"use client";

import { useState, type FormEvent } from "react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";

export function ProjectForm() {
  const router = useRouter();
  const [name, setName] = useState("");
  const [slug, setSlug] = useState("");
  const [slugEdited, setSlugEdited] = useState(false);
  const [repository, setRepository] = useState("");
  const [branch, setBranch] = useState("main");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(repository.trim())) {
      setError("Enter the repository as owner/repository, for example acme/my-app.");
      return;
    }
    setSaving(true);
    setError("");
    try {
      const response = await fetch("/api/forge/projects", {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name, slug, repository: repository.trim(), default_branch: branch }),
      });
      if (!response.ok) {
        throw new Error(response.status === 409 ? "A project with this identifier already exists." : response.status === 403 ? "You do not have permission to create projects." : `Could not create project (${response.status}). Check the details and try again.`);
      }
      const project = await response.json() as { id: string };
      router.push(`/workflows?project=${encodeURIComponent(project.id)}&onboarding=1`);
      router.refresh();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not reach Forge.");
    } finally {
      setSaving(false);
    }
  }

  return <Card className="max-w-2xl"><CardHeader><CardTitle>Repository details</CardTitle><CardDescription>After creating the project, you can validate and save its first workflow.</CardDescription></CardHeader><CardContent>
    <form onSubmit={submit} className="space-y-5">
      <div className="space-y-2"><Label htmlFor="name">Project name</Label><Input id="name" required value={name} onChange={(event) => { const value = event.target.value; setName(value); if (!slugEdited) setSlug(value.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 64)); }} placeholder="My application" /></div>
      <div className="space-y-2"><Label htmlFor="slug">Project identifier</Label><Input id="slug" required maxLength={64} pattern="[a-z0-9-]+" value={slug} onChange={(event) => { setSlugEdited(true); setSlug(event.target.value); }} /><p className="text-xs text-muted-foreground">Lowercase letters, numbers, and hyphens.</p></div>
      <div className="space-y-2"><Label htmlFor="repository">GitHub repository</Label><Input id="repository" required value={repository} onChange={(event) => setRepository(event.target.value)} placeholder="owner/repository" /><p className="text-xs text-muted-foreground">Use the GitHub owner and repository name. Access is configured on the runner.</p></div>
      <div className="space-y-2"><Label htmlFor="branch">Default branch</Label><Input id="branch" required value={branch} onChange={(event) => setBranch(event.target.value)} /></div>
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      <div className="flex items-center gap-4"><Button type="submit" disabled={saving}>{saving ? "Creating…" : "Create and set up workflow"}</Button><Link href="/projects" className="text-sm underline">Cancel</Link></div>
    </form>
  </CardContent></Card>;
}
