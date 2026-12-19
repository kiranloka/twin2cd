import { PageHeader } from "@/components/dashboard/page-header";
import { RunnerForm } from "./runner-form";

export default function NewRunnerPage() {
  return <div className="flex flex-col gap-8"><PageHeader title="Connect a runner" description="Register a machine that can execute your workflows." /><RunnerForm /></div>;
}
