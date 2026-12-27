const { LanguageClient, TransportKind } = require('vscode-languageclient/node')
let client

exports.activate = async (context) => {
  client = new LanguageClient(
    'kumir3',
    'КуМир 3',
    {
      module: context.asAbsolutePath('dist/server.js'),
      transport: TransportKind.stdio,
    },
    { documentSelector: [{ language: 'kumir' }] },
  )
  await client.start()
}
exports.deactivate = () => client?.stop()
