import { RelayHostRoom, type WorkerEnv } from '../../src/worker'

/** The real room, plus the one thing the proof needs to see: which instance answered. */
export class ProofRoom extends RelayHostRoom {
  private readonly instance = crypto.randomUUID()

  override async fetch(request: Request): Promise<Response> {
    if (new URL(request.url).pathname === '/instance') return new Response(this.instance)
    return super.fetch(request)
  }
}

export default {
  fetch(request: Request, env: { ROOM: WorkerEnv['RELAY_ROOMS'] }): Promise<Response> {
    const room = new URL(request.url).searchParams.get('room') ?? 'r'
    return env.ROOM.get(env.ROOM.idFromName(room)).fetch(request)
  }
}
