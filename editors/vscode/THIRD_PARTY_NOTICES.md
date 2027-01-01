# Third-party notices

The TextMate grammars in `syntaxes/` are copied unchanged from
[mshr-h/vscode-verilog-hdl-support](https://github.com/mshr-h/vscode-verilog-hdl-support),
at commit `0d80d252c8e12cde307fdff2c643e124145338b7`.

## vscode-verilog-hdl-support

Files: `syntaxes/systemverilog.tmLanguage.json`, `syntaxes/verilog.tmLanguage.json`

```
The MIT License (MIT)

Copyright (c) 2016-2022 Masahiro H

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## VSCode-SystemVerilog

`syntaxes/systemverilog.tmLanguage.json` derives from
[eirikpre/VSCode-SystemVerilog](https://github.com/eirikpre/VSCode-SystemVerilog)'s
`syntaxes/systemverilog.tmLanguage.yaml`.

```
MIT License

Copyright (c) 2018 Eirik Prestegårdshus

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## TextMate Verilog bundle

`syntaxes/verilog.tmLanguage.json` derives from
[textmate/verilog.tmbundle](https://github.com/textmate/verilog.tmbundle)'s
`Syntaxes/Verilog.tmLanguage`.

```
Permission to copy, use, modify, sell and distribute this
software is granted. This software is provided "as is" without
express or implied warranty, and with no claim as to its
suitability for any purpose.
```

## Bundled packages

- `out/extension.js` bundles the language client and what it depends on, whose
  licences are in `out/THIRD_PARTY_LICENSES.txt`.
- The `astli` in `bundled/`, where there is one, contains the crates whose
  licences are in `bundled/THIRD_PARTY_LICENSES.txt`.
