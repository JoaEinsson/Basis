import { getArtworkThumbnail } from "../../lib/tauri";

type Receive = (source: string | null) => void;
type Job = {
  key: string;
  dimension: 64 | 128 | 256 | 512;
  listeners: Set<Receive>;
  running: boolean;
  priority: boolean;
};
const pending = new Map<string, Job>();
const cache = new Map<string, string>();
const byteLimit = 12 * 1024 * 1024;
let bytes = 0;
let active = 0;

function remember(id: string, value: string) {
  bytes += value.length * 2;
  cache.set(id, value);
  while (bytes > byteLimit || cache.size > 240) {
    const oldest = cache.keys().next().value!;
    bytes -= cache.get(oldest)!.length * 2;
    cache.delete(oldest);
  }
}

function drain() {
  if (active >= 4) return;
  let next: Job | undefined;
  for (const job of pending.values()) {
    if (job.running) continue;
    if (!next || job.priority) next = job;
    if (job.priority) break;
  }
  if (!next) return;
  const job = next;
  const id = job.key + ":" + job.dimension;
  job.running = true;
  active++;
  void getArtworkThumbnail(job.key, job.dimension)
    .catch(() => null)
    .then((value) => {
      pending.delete(id);
      if (value) remember(id, value);
      for (const receive of job.listeners) receive(value);
    })
    .finally(() => {
      active--;
      drain();
    });
}

export function requestThumbnail(
  key: string,
  dimension: Job["dimension"],
  priority: boolean,
  receive: Receive,
) {
  const id = key + ":" + dimension;
  const cached = cache.get(id);
  if (cached) {
    cache.delete(id);
    cache.set(id, cached);
    receive(cached);
    return;
  }
  const job: Job = pending.get(id) ?? {
    key,
    dimension,
    priority,
    running: false,
    listeners: new Set(),
  };
  job.priority ||= priority;
  job.listeners.add(receive);
  pending.set(id, job);
  drain();
  return () => {
    job.listeners.delete(receive);
    if (!job.running && !job.listeners.size) pending.delete(id);
  };
}
