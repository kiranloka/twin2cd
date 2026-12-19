import { NextRequest, NextResponse } from "next/server";
import { forgeApiConfig } from "@/lib/forge-api";

async function proxy(request: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  const { base, token } = forgeApiConfig();
  if (!base || !token) return NextResponse.json({ error: "Forge API is not configured" }, { status: 503 });
  const { path } = await context.params;
  const upstream = new URL(`/api/v1/${path.map(encodeURIComponent).join("/")}`, base);
  upstream.search = request.nextUrl.search;
  try {
    const response = await fetch(upstream, {
      method: request.method,
      headers: { authorization: `Bearer ${token}`, ...(request.method === "POST" ? { "content-type": "application/json" } : {}) },
      ...(request.method === "POST" ? { body: await request.text() } : {}),
      cache: "no-store",
    });
    return new NextResponse(response.body, { status: response.status, headers: { "content-type": response.headers.get("content-type") ?? "application/json" } });
  } catch {
    return NextResponse.json({ error: "Forge API is unavailable" }, { status: 502 });
  }
}

export const GET = proxy;

export async function POST(request: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  const origin = request.headers.get("origin");
  const host = request.headers.get("host");
  let originHost: string | undefined;
  try { originHost = origin ? new URL(origin).host : undefined; } catch { originHost = undefined; }
  if (!originHost || !host || originHost !== host) {
    return NextResponse.json({ error: "Invalid request origin" }, { status: 403 });
  }
  const { path } = await context.params;
  if (!(path.length === 1 && ["projects", "workflows", "project-secrets"].includes(path[0])) && !(path.length === 2 && path[0] === "runners" && path[1] === "register")) {
    return NextResponse.json({ error: "Not found" }, { status: 404 });
  }
  return proxy(request, context);
}

export async function DELETE(request: NextRequest, context: { params: Promise<{ path: string[] }> }) {
  const origin = request.headers.get("origin");
  let originHost: string | undefined;
  try { originHost = origin ? new URL(origin).host : undefined; } catch { originHost = undefined; }
  if (!originHost || originHost !== request.headers.get("host")) return NextResponse.json({ error: "Invalid request origin" }, { status: 403 });
  const { path } = await context.params;
  if (path.length !== 2 || path[0] !== "project-secrets") return NextResponse.json({ error: "Not found" }, { status: 404 });
  return proxy(request, context);
}
