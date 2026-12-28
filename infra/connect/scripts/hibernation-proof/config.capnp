using Workerd = import "/workerd/workerd.capnp";

const config :Workerd.Config = (
  services = [(name = "main", worker = .proof)],
  sockets = [(name = "http", address = "127.0.0.1:8799", http = (), service = "main")]
);

const proof :Workerd.Worker = (
  modules = [(name = "worker.js", esModule = embed "dist/worker.js")],
  compatibilityDate = "2025-03-01",
  durableObjectNamespaces = [(className = "ProofRoom", uniqueKey = "relay-hibernation-proof")],
  durableObjectStorage = (inMemory = void),
  bindings = [(name = "ROOM", durableObjectNamespace = "ProofRoom")]
);
