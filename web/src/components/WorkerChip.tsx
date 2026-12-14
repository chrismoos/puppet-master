import type { Worker } from "@puppet-master/client-core/gen/pm/v1/pm_pb";
import { LOCAL_WORKER_ID } from "@puppet-master/client-core/format";

export function WorkerChip({ worker }: { worker: Worker }) {
  const title = worker.hostname ? `${worker.name} (${worker.hostname})` : worker.name;
  return (
    <span
      className={`worker-chip ${worker.online ? "" : "worker-chip-offline"}`}
      title={title}
    >
      <span className="worker-chip-dot" aria-hidden="true" />
      <span className="worker-chip-name">{worker.name}</span>
      {!worker.online && <span className="worker-chip-state">offline</span>}
    </span>
  );
}

export function ProfileChip({ name }: { name: string }) {
  return (
    <span className="profile-chip" title={name}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M8 2.2 13.2 5.1v5.8L8 13.8 2.8 10.9V5.1zM8 8.1 13.2 5.1M8 8.1 2.8 5.1M8 8.1v5.7" />
      </svg>
      <span className="profile-chip-name">{name}</span>
    </span>
  );
}

export function UnavailableWorkerChip({ workerId }: { workerId: bigint }) {
  const local = workerId === LOCAL_WORKER_ID;
  return (
    <span className="worker-chip worker-chip-offline" title={local ? "Local worker is disabled for this daemon" : `Worker ${workerId} is not registered`}>
      <span className="worker-chip-dot" aria-hidden="true" />
      <span className="worker-chip-name">{local ? "local" : `worker ${workerId}`}</span>
      <span className="worker-chip-state">{local ? "disabled" : "unavailable"}</span>
    </span>
  );
}
