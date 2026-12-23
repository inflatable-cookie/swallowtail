// The frozen native peer owns this stdio transport. The driver owns and
// waits for the lease host, so native teardown cannot kill its journal writer.
import { connect } from "node:net";

const socket = connect(Number(process.argv[2]), "127.0.0.1");
process.stdin.pipe(socket);
socket.pipe(process.stdout);
socket.on("close", () => process.stdin.pause());
