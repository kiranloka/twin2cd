"use client";

import { useEffect, useState } from "react";
import { StatusBadge } from "@/components/dashboard/status-badge";

type Job = { job_id: string; name: string; status: string; steps: { index: number; name: string; status: string; exit_code: number | null }[] };

export function JobStatus({ runId, initialJobs }: { runId: string; initialJobs: Job[] | null }) {
  const [jobs, setJobs] = useState(initialJobs);
  const [error, setError] = useState(initialJobs === null);
  useEffect(() => {
    const controller = new AbortController();
    async function poll() {
      try {
        const response = await fetch(`/api/forge/runs/${encodeURIComponent(runId)}/jobs`, { cache: "no-store", signal: controller.signal });
        if (!response.ok) throw new Error("Job request failed");
        const data = await response.json() as Job[];
        if (!controller.signal.aborted) { setJobs(data); setError(false); }
      } catch {
        if (!controller.signal.aborted) setError(true);
      }
    }
    const timer = window.setInterval(poll, 3000);
    return () => { window.clearInterval(timer); controller.abort(); };
  }, [runId]);
  return <section className="rounded-lg border p-4"><h2 className="mb-3 font-semibold">Jobs</h2>
    {error && <p role="alert" className="mb-2 text-sm text-destructive">Could not refresh job status.</p>}
    {jobs?.length === 0 && <p className="text-sm text-muted-foreground">No jobs found.</p>}
    {jobs && <ul className="space-y-4">{jobs.map((job) => <li key={job.job_id} className="rounded-md border p-3">
      <div className="flex items-center justify-between gap-3 font-medium"><span>{job.name}</span><StatusBadge status={job.status} /></div>
      {job.steps?.length > 0 && <ol className="mt-3 space-y-2 border-t pt-3">{job.steps.map((step) => <li key={step.index} className="flex items-center justify-between gap-3 text-sm"><span>{step.name}{step.exit_code != null && step.exit_code !== 0 && <span className="ml-2 text-muted-foreground">Exit {step.exit_code}</span>}</span><StatusBadge status={step.status} /></li>)}</ol>}
    </li>)}</ul>}
  </section>;
}
