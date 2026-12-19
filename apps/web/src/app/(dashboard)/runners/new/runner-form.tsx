"use client";

import { useState, type FormEvent } from "react";
import Link from "next/link";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

export function RunnerForm() {
  const [name, setName] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [registration, setRegistration] = useState<{ runner_id: string; token: string } | null>(null);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setSaving(true);
    setError("");
    try {
      const response = await fetch("/api/forge/runners/register", {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ runner_id: `runner-${crypto.randomUUID()}`, name: name.trim(), platform: "unknown", architecture: "unknown", labels: [], executors: ["native"], capacity: { cpu: 1, memory_mb: 1024, max_concurrent_jobs: 1 } }),
      });
      if (!response.ok) throw new Error(response.status === 403 ? "You do not have permission to register runners." : `Registration failed (${response.status}).`);
      setRegistration(await response.json());
    } catch (err) {
      setError(err instanceof Error ? err.message : "Could not reach Forge.");
    } finally { setSaving(false); }
  }

  return <Card className="max-w-2xl"><CardHeader><CardTitle>{registration ? "Runner registered" : "Runner details"}</CardTitle><CardDescription>{registration ? "Save this token now. It will not be shown again." : "Choose a name to identify this machine in Forge."}</CardDescription></CardHeader><CardContent>
    {registration ? <div className="space-y-5">
      <div className="space-y-2"><Label htmlFor="runner-id">Runner ID</Label><Input id="runner-id" readOnly value={registration.runner_id} /></div>
      <div className="space-y-2"><Label htmlFor="runner-token">Runner token</Label><Input id="runner-token" readOnly value={registration.token} autoComplete="off" /></div>
      <p className="text-sm text-muted-foreground">Set FORGE_RUNNER_ID and FORGE_RUNNER_TOKEN on the runner. Set FORGE_CONTROLLER_GRPC_URL to the controller’s HTTPS gRPC address, then start the runner. Keep the token in a restricted environment file.</p>
      <p className="text-sm text-muted-foreground">The controller needs a TLS certificate for the runner endpoint. The public dashboard is hosted separately at twin2cd.reviate0.com.</p>
      <Link href="/runners" className="text-sm underline">View runners</Link>
    </div> : <form onSubmit={submit} className="space-y-5">
      <div className="space-y-2"><Label htmlFor="runner-name">Runner name</Label><Input id="runner-name" value={name} onChange={(event) => setName(event.target.value)} required maxLength={100} placeholder="Build server" /></div>
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      <div className="flex items-center gap-4"><Button type="submit" disabled={saving || !name.trim()}>{saving ? "Registering…" : "Register runner"}</Button><Link href="/runners" className="text-sm underline">Cancel</Link></div>
    </form>}
  </CardContent></Card>;
}
