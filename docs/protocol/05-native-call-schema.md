# Native call schema

Decoded from the `ttcpic`/`ttcpie` descriptor tables in the native client libraries: 21.9, and 11.2.0.4 for the calls that 21.9 no longer has. Each call is a
`TTIFUN` (3) or piggyback (17) message: function code, sequence number, then these fields in order.

* **scalar** fields are written inline, in the [encoding](03-ttc.md#primitives) agreed for integers. The type gives the native width.
* **ptr** fields say whether the value is present: one byte, 1 or 0, in universal form, eight bytes in native form. The data of present **in** pointers follows the whole block, in field order.
* **out** pointers are returned in the `TTIRPA` (8) reply, in field order. For **out array** fields the element count precedes the elements, and the matching length field is not repeated.
* **min ver** is the negotiated TTC field version (compile capability 7) from which the field is sent. The versions are listed in [03-ttc](03-ttc.md#field-versions).

The page is generated from [`table.rs`](../../src/ttc/schema/table.rs).

## 8 (0x08) CLOSE

Native descriptor `piecls`.

| field | type | attributes | min ver |
|---|---|---|---|
| clscid | SWORD | scalar |  |

## 43 (0x2b) DESCRIBE_ARRAY

Native descriptor `piedsa`.

| field | type | attributes | min ver |
|---|---|---|---|
| dsacid | SWORD | scalar |  |
| dsapos | SWORD | scalar |  |
| dsarnit | UB2 | ptr out |  |
| dsauds | struct 639 | ptr out |  |
| dsanuds | SWORD | scalar |  |
| dsarnuds | UB2 | ptr out |  |
| dsanmb | CHR | ptr out |  |
| dsanml | SWORD | scalar |  |
| dsarnml | UB2 | ptr out |  |

## 59 (0x3b) VERSION

Native descriptor `piever`.

| field | type | attributes | min ver |
|---|---|---|---|
| vertxt | CHR | ptr out opt |  |
| vertxtl | SWORD | scalar |  |
| vertxtr | UB2 | ptr out opt |  |
| vernump | UB4 | ptr out opt |  |
| verformat | UB4 | in opt | 11 |

## 67 (0x43) K2RPC

Native descriptor `piek2rpc`.

| field | type | attributes | min ver |
|---|---|---|---|
| k2rpccur | SWORD | opt |  |
| k2rpctyp | UB4 | opt |  |
| k2rpci4 | SB4 | ptr in opt |  |
| k2rpci4l | SWORD | opt |  |
| k2rpci1 | UB1 | ptr in opt |  |
| k2rpci1l | SWORD | opt |  |
| k2rpcis | CHR | ptr in opt |  |
| k2rpcisl | SWORD | opt |  |
| k2rpco4 | SB4 | ptr out opt |  |
| k2rpco4l | SWORD | opt |  |
| k2rpco4r | UB2 | ptr out opt |  |
| k2rpco1 | UB1 | ptr out opt |  |
| k2rpco1l | SWORD | opt |  |
| k2rpco1r | UB2 | ptr out opt |  |
| k2rpcos | CHR | ptr out opt |  |
| k2rpcosl | SWORD | opt |  |
| k2rpcosr | UB2 | ptr out opt |  |
| k2rpciub4 | UB4 | ptr in opt | 8 |
| k2rpciub4l | SWORD | opt | 8 |
| k2rpcoub4 | UB4 | ptr out opt | 8 |
| k2rpcoub4l | SWORD | opt | 8 |
| k2rpcoub4r | UB2 | ptr out opt | 8 |

## 92 (0x5c) KOD

Native descriptor `pieoko`.

| field | type | attributes | min ver |
|---|---|---|---|
| okooper | SWORD | scalar |  |
| okocnt | UB4 | ptr in out opt |  |
| okoety | UB4 | opt |  |
| okorfp | UB1 | ptr out opt |  |
| okorfr | UB2 | ptr out opt |  |
| okofdo | UB1 | ptr out opt |  |
| okofdl | UB2 | ptr out opt |  |
| okorep | UB1 | ptr in opt |  |
| okorer | UB4 | opt |  |
| okoalst | UB2 | ptr out opt |  |
| okoalsl | UB4 | opt |  |
| okoacnt | UB4 | ptr out opt |  |

## 94 (0x5e) ALL8

Native descriptor `pieal8`.

| field | type | attributes | min ver |
|---|---|---|---|
| al8opt | UB4 | scalar |  |
| al8csr | SWORD | opt |  |
| al8sqlp | CHR | ptr in opt |  |
| al8sqll | SWORD | scalar |  |
| al8i4 | UB4 | ptr in opt |  |
| al8i4l | SWORD | opt |  |
| al8o4 | UB4 | ptr out opt array |  |
| al8o4l | UB2 | ptr out opt |  |
| al8pfbsz | UB4 | opt |  |
| al8pfurc | UB4 | opt |  |
| al8mls | UB4 | opt |  |
| al8bno | KVAL | ptr in opt |  |
| al8bnn | SWORD | opt |  |
| al8app | UB4 | ptr out opt |  |
| al8txn | UB1 | ptr out opt array |  |
| al8txl | UB2 | ptr out opt |  |
| al8kv | struct 431 | ptr out opt array |  |
| al8kvl | UB2 | ptr out opt |  |
| al8doac | KVAL | ptr in opt | 1 |
| al8dnac | SWORD | opt | 1 |
| al8regid | UB4 | in opt | 4 |
| al8objlist | UB1 | ptr out opt array | 4 |
| al8objlen | UB4 | ptr out opt | 4 |
| al8blv | UB4 | ptr in opt | 5 |
| al8blvl | UB4 | in opt | 5 |
| al8dnam | UB1 | ptr in opt | 5 |
| al8dnaml | UB4 | in opt | 5 |
| al8regid_msb | UB4 | in opt | 5 |
| al8pidmlrc | UB8 | ptr out opt | 7 |
| al8pidmlrcbl | UB4 | opt | 7 |
| al8pidmlrcl | UB4 | ptr out opt | 7 |
| al8sqlsig | UB1 | ptr in opt | 8 |
| al8sqlsigl | UB4 | in opt | 8 |
| al8sqlid | CHR | ptr out opt | 8 |
| al8sqlidbl | UB4 | opt | 8 |
| al8sqlidl | UB4 | ptr out opt | 8 |
| al8chunkids | UB4 | ptr in opt | 9 |
| al8chunkidsl | UB4 | opt | 9 |

## 96 (0x60) LOB_OPS

Native descriptor `pielob`.

| field | type | attributes | min ver |
|---|---|---|---|
| lobsrc | UB1 | ptr in out opt |  |
| lobslen | SWORD | scalar |  |
| lobdst | UB1 | ptr in out opt |  |
| lobdlen | SWORD | opt |  |
| lobsoff_oldub4 | UB4 | opt |  |
| lobdoff_oldub4 | UB4 | opt |  |
| lobchr | UB2 | ptr in out opt |  |
| lobamt_oldub4 | UB4 | ptr in out opt |  |
| lobnull | SB1 | ptr out opt |  |
| lobops | UB4 | scalar |  |
| lobscn | UB4 | ptr in opt |  |
| lobscnl | SWORD | opt |  |
| lobsoff | UB8 | opt | 3 |
| lobdoff | UB8 | opt | 3 |
| lobamt | UB8 | ptr in out opt | 3 |
| lobsrcarr | UB1 | ptr in out opt | 4 |
| lobsrcarrlen | SWORD | opt | 4 |
| lobamtarr | UB8 | ptr in opt | 4 |
| lobamtarrlen | SWORD | opt | 4 |
| lobsoffarr | UB8 | ptr in opt | 4 |
| lobsoffarrlen | SWORD | opt | 4 |

## 98 (0x62) DESCRIBE_QUERY

Native descriptor `piedny`.

| field | type | attributes | min ver |
|---|---|---|---|
| dnytyp | UB1 | scalar |  |
| dnycsr | SWORD | opt |  |
| dnysqlp | CHR | ptr in opt |  |
| dnysqll | SWORD | scalar |  |
| dnysqlt | UB4 | scalar |  |
| dnyuds | struct 639 | ptr out opt array |  |
| dnyrnuds | UB2 | ptr out opt |  |

## 103 (0x67) TX_START_END

Native descriptor `piexid`.

| field | type | attributes | min ver |
|---|---|---|---|
| xidopc | SWORD | scalar |  |
| xidctx | UB1 | ptr in opt |  |
| xidctl | SWORD | opt |  |
| xidfmt | UB4 | opt |  |
| xidgln | UB4 | opt |  |
| xidbln | UB4 | opt |  |
| xidxid | UB1 | ptr in opt |  |
| xidlen | SWORD | opt |  |
| xidflg | UB4 | opt |  |
| xidtim | SWORD | opt |  |
| xidapp | UB4 | ptr in out opt |  |
| xidtxn | UB1 | ptr out opt array |  |
| xidtxl | UB2 | ptr out opt |  |
| xidinm | CHR | ptr in opt | 5 |
| xidinl | SWORD | opt | 5 |
| xidxnm | CHR | ptr in opt | 5 |
| xidxnl | SWORD | opt | 5 |

## 104 (0x68) TX_CHANGE_STATE

Native descriptor `pietxn`.

| field | type | attributes | min ver |
|---|---|---|---|
| txnopc | SWORD | scalar |  |
| txnctx | UB1 | ptr in opt |  |
| txnctl | SWORD | opt |  |
| txnfmt | UB4 | opt |  |
| txngln | UB4 | opt |  |
| txnbln | UB4 | opt |  |
| txnxid | UB1 | ptr in opt |  |
| txnlen | SWORD | opt |  |
| txntim | SWORD | opt |  |
| txnins | UB4 | opt |  |
| txnous | UB4 | ptr out opt |  |
| txnflg | UB4 | in opt | 4 |

## 105 (0x69) CLOSE_CURSORS

Native descriptor `piecca`.

| field | type | attributes | min ver |
|---|---|---|---|
| ccacsn | UB4 | ptr in opt |  |
| ccacnl | UB4 | in opt |  |

## 115 (0x73) AUTH

Native descriptor `pieauth`.

| field | type | attributes | min ver |
|---|---|---|---|
| authusr | CHR | ptr in opt |  |
| authusrl | SWORD | scalar |  |
| authflg | UB4 | opt |  |
| authivl | struct 407 | ptr in opt |  |
| authivln | UB4 | opt |  |
| authovl | struct 407 | ptr out opt array |  |
| authovln | UB2 | ptr out opt |  |

## 118 (0x76) SESSION_KEY

Native descriptor `pieauth`.

| field | type | attributes | min ver |
|---|---|---|---|
| authusr | CHR | ptr in opt |  |
| authusrl | SWORD | scalar |  |
| authflg | UB4 | opt |  |
| authivl | struct 407 | ptr in opt |  |
| authivln | UB4 | opt |  |
| authovl | struct 407 | ptr out opt array |  |
| authovln | UB2 | ptr out opt |  |

## 119 (0x77) DESCRIBE_ANY

Native descriptor `piedsy`.

| field | type | attributes | min ver |
|---|---|---|---|
| dsyonam | CHR | ptr in |  |
| dsyolen | SWORD | scalar |  |
| dsytyp | UB1 | opt |  |
| dsylvl | UB4 | opt |  |
| dsybfp | struct 458 | ptr out opt array |  |
| dsybfl | UB2 | ptr out |  |
| dsyflag | UB4 | opt |  |

## 120 (0x78) CANCEL_CURSORS

Native descriptor `piecca`.

| field | type | attributes | min ver |
|---|---|---|---|
| ccacsn | UB4 | ptr in opt |  |
| ccacnl | UB4 | in opt |  |

## 121 (0x79) AQ_ENQUEUE

Native descriptor `pieaqe`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqeqnm | CHR | ptr in opt |  |
| aqeqnl | SWORD | opt |  |
| aqempr | struct 462 | in |  |
| aqerec | struct 431 | ptr in opt |  |
| aqerel | SWORD | opt |  |
| aqevis | SB4 | opt |  |
| aqermi | UB1 | ptr in opt |  |
| aqerml | SWORD | opt |  |
| aqeseq | SB4 | opt |  |
| aqetoi | UB1 | ptr in opt |  |
| aqetol | SWORD | opt |  |
| aqever | UB2 | in opt |  |
| aqepay | struct 74 | ptr in opt |  |
| aqeraw | UB1 | ptr in opt |  |
| aqeral | UB4 | opt |  |
| aqemsi | UB1 | ptr out opt |  |
| aqemsl | SWORD | opt |  |
| aqeflg | UB4 | opt |  |
| aqeext | struct 431 | ptr out opt array | 1 |
| aqeexl | UB2 | ptr out opt | 1 |
| aqeex2 | struct 431 | ptr in opt | 1 |
| aqee2l | SWORD | opt | 1 |
| aqessn | UB1 | ptr in opt | 2 |
| aqelss | SWORD | opt | 2 |
| aqeack | UB1 | ptr out opt | 2 |
| aqemal | SWORD | opt | 2 |
| aqelac | UB2 | ptr out opt | 2 |
| aqecor | CHR | ptr in opt | 4 |
| aqecol | SWORD | opt | 4 |
| aqesnm | CHR | ptr in opt | 4 |
| aqesnl | SWORD | opt | 4 |
| aqesdr | CHR | ptr in opt | 4 |
| aqesdl | SWORD | opt | 4 |
| aqecsid | UB2 | ptr in out opt | 4 |
| aqencsid | UB2 | ptr in out opt | 4 |
| aqepayjson | struct 119 | ptr in opt | 14 |

## 122 (0x7a) AQ_DEQUEUE

Native descriptor `pieaqd`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqdqnm | CHR | ptr in opt |  |
| aqdqnl | SWORD | opt |  |
| aqdmpr | struct 462 | ptr out opt array |  |
| aqdmpl | UB2 | ptr out opt |  |
| aqdrec | struct 431 | ptr out opt array |  |
| aqdrel | UB2 | ptr out opt |  |
| aqdcnm | CHR | ptr in opt |  |
| aqdcnl | SWORD | opt |  |
| aqdmod | SB4 | opt |  |
| aqdnav | SB4 | opt |  |
| aqdvis | SB4 | opt |  |
| aqdwai | SB4 | opt |  |
| aqdsmi | UB1 | ptr in opt |  |
| aqdsml | SWORD | opt |  |
| aqdcor | CHR | ptr in opt |  |
| aqdcol | SWORD | opt |  |
| aqdtoi | UB1 | ptr in opt |  |
| aqdtol | SWORD | opt |  |
| aqdver | UB2 | in opt |  |
| aqdpay | struct 74 | ptr out opt |  |
| aqdmsi | UB1 | ptr out opt |  |
| aqdmsl | SWORD | opt |  |
| aqdflg | UB4 | opt |  |
| aqdcnd | CHR | ptr in opt | 1 |
| aqdcdl | SWORD | opt | 1 |
| aqdext | struct 431 | ptr in opt | 1 |
| aqdexl | SWORD | opt | 1 |
| aqdpayjson | struct 119 | ptr out opt | 14 |
| aqdshr | UB4 | in opt | 16 |

## 125 (0x7d) KPN_NOTIFY

Native descriptor `piekpn`.

| field | type | attributes | min ver |
|---|---|---|---|
| kpnopc | UB1 | opt |  |
| kpnmod | UB4 | opt |  |
| kpnusr | CHR | ptr in opt |  |
| kpnusrl | UB4 | opt |  |
| kpnloc | CHR | ptr in opt |  |
| kpnlocl | UB4 | opt |  |
| kpnsuba | struct 455 | ptr in opt |  |
| kpnsubn | UB4 | opt |  |
| kpnprs | UB2 | in opt |  |
| kpnver | UB2 | in opt |  |
| kpnret | struct 535 | ptr out opt array | 4 |
| kpnrl | UB4 | ptr out opt | 4 |
| kpngret | struct 585 | ptr out opt array | 5 |
| kpngrl | UB4 | ptr out opt | 5 |
| kpninst | struct 625 | ptr out opt array | 7 |
| kpninstl | UB4 | ptr out opt | 7 |
| kpngcret | struct 624 | ptr out opt array | 7 |
| kpngcretl | UB4 | ptr out opt | 7 |
| kpncid | CHR | ptr out opt | 7 |
| kpncidbl | SWORD | opt | 7 |
| kpncidl | UB2 | ptr out opt | 7 |

## 126 (0x7e) AQ_LISTEN

Native descriptor `pieaql`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqlals | struct 431 | ptr in opt |  |
| aqlall | SWORD | opt |  |
| aqlwai | SB4 | opt |  |
| aqlrag | struct 431 | ptr out opt array |  |
| aqlral | UB2 | ptr out opt |  |
| aqlflg | UB4 | opt |  |
| aqlfl2 | UB4 | ptr in out opt | 4 |

## 127 (0x7f) TX_OTC

Native descriptor `pieotc`.

| field | type | attributes | min ver |
|---|---|---|---|
| otcact | SWORD | scalar |  |
| otcndb | SWORD | scalar |  |
| otcxid | UB4 | ptr in |  |
| otcxln | SWORD | scalar |  |
| otcdbn | CHR | ptr in opt |  |
| otcdbl | SWORD | opt |  |
| otcdil | UB4 | ptr in opt |  |
| otcoln | SWORD | opt |  |
| otcost | CHR | ptr in opt |  |
| otcosl | SWORD | opt |  |
| otcoil | UB4 | ptr in opt |  |
| otcoal | SWORD | opt |  |
| otccst | CHR | ptr in opt |  |
| otccsl | SWORD | opt |  |
| otccil | UB4 | ptr in opt |  |
| otccal | SWORD | opt |  |
| otccmt | CHR | ptr in opt |  |
| otccml | SWORD | opt |  |
| otcdat | struct 431 | ptr in |  |
| otcdln | SWORD | scalar |  |

## 128 (0x80) DIRPATH_PREPARE

Native descriptor `piedpp`.

| field | type | attributes | min ver |
|---|---|---|---|
| dppopc | UB4 | in |  |
| dppiparm | struct 431 | ptr in opt |  |
| dppiparml | SWORD | opt |  |
| dppi4 | UB4 | ptr in opt |  |
| dppi4l | SWORD | opt |  |
| dppuds | struct 639 | ptr out opt array |  |
| dpprnuds | UB2 | ptr out opt |  |
| dppoparm | struct 431 | ptr out opt array |  |
| dppoparml | UB2 | ptr out opt |  |
| dppo4 | UB4 | ptr out opt array |  |
| dppo4l | UB2 | ptr out opt |  |

## 129 (0x81) DIRPATH_LOAD_STREAM

Native descriptor `piedpls`.

| field | type | attributes | min ver |
|---|---|---|---|
| dplscsr | SWORD | scalar |  |
| dplsbuf | UB1 | ptr in opt |  |
| dplsbfl | UB4 | opt |  |
| dplsvrsn | UB4 | opt |  |
| dplsi4 | UB4 | ptr in opt |  |
| dplsi4l | SWORD | opt |  |
| dplso4 | UB4 | ptr out opt array |  |
| dplso4l | UB2 | ptr out opt |  |

## 130 (0x82) DIRPATH_MISC_OP

Native descriptor `piedpmop`.

| field | type | attributes | min ver |
|---|---|---|---|
| dpmopopc | UB4 | in |  |
| dpmopcsr | SWORD | opt |  |
| dpmopi4 | UB4 | ptr in opt |  |
| dpmopi4l | SWORD | opt |  |
| dpmopo4 | UB4 | ptr out opt array |  |
| dpmopo4l | UB2 | ptr out opt |  |

## 135 (0x87) SET_CLIENT_INFO

Native descriptor `piecid`.

| field | type | attributes | min ver |
|---|---|---|---|
| cidnam | struct 431 | ptr in opt |  |
| cidser | struct 431 | ptr out opt |  |
| cidflag | UB4 | opt |  |
| cidcid | CHR | ptr in opt | 3 |
| cidcidl | UB4 | opt | 3 |
| cidmod | CHR | ptr in opt | 3 |
| cidmodl | UB4 | opt | 3 |
| cidact | CHR | ptr in opt | 3 |
| cidactl | UB4 | opt | 3 |
| cideci | CHR | ptr in opt | 3 |
| cidecil | UB4 | opt | 3 |
| cidcct | UB1 | in opt | 3 |
| cidecs | UB2 | in opt | 3 |
| cidcin | CHR | ptr in opt | 3 |
| cidcinl | UB4 | opt | 3 |
| cidkstk | UB1 | ptr in opt | 3 |
| cidlkstk | UB4 | opt | 3 |
| cidktgt | UB1 | ptr in opt | 3 |
| cidlktgt | UB4 | opt | 3 |
| ciddbop | CHR | ptr in opt | 7 |
| ciddbopl | UB4 | opt | 7 |

## 138 (0x8a) SPFILE_PUT

Native descriptor `piespfp`.

| field | type | attributes | min ver |
|---|---|---|---|
| spfpmsg | CHR | ptr out |  |
| spfpbfl | SWORD | scalar |  |
| spfprtl | UB2 | ptr out |  |
| spfperc | SWORD | ptr out |  |
| spfpflg | SWORD | opt |  |
| spfpext | struct 431 | ptr in opt |  |
| spfpexc | SWORD | in opt |  |
| spfpextb | struct 431 | ptr out opt array |  |
| spfpexcb | UB2 | ptr out opt |  |

## 139 (0x8b) KPFC

Native descriptor `piekpfc`.

| field | type | attributes | min ver |
|---|---|---|---|
| kpfcflgi | UB4 | in |  |
| kpfcver | UB1 | ptr in opt |  |
| kpfcverl | SWORD | in opt |  |
| kpfcnbuf | UB4 | in opt |  |
| kpfcbufsz | UB4 | in opt |  |
| kpfcbidi | UB1 | ptr in opt |  |
| kpfcbidil | UB1 | in opt |  |
| kpfcbido | UB1 | ptr out opt |  |
| kpfcbidol | UB4 | opt |  |
| kpfcbidrl | UB4 | ptr out opt |  |
| kpfcflgo | UB4 | ptr out opt |  |

## 144 (0x90) DIRPATH_UNLOAD_STREAM

Native descriptor `piedpuls`.

| field | type | attributes | min ver |
|---|---|---|---|
| dpulscsr | SWORD | scalar |  |
| dpulsvrsn | UB4 | opt |  |
| dpulsi4 | UB4 | ptr in opt |  |
| dpulsi4l | SWORD | opt |  |
| dpulsbuf | UB1 | ptr out opt |  |
| dpulsbfl | UB4 | in opt |  |
| dpulsbfu | UB4 | ptr out opt |  |
| dpulsmor | UB1 | ptr out |  |
| dpulsrct | UB4 | ptr out |  |
| dpulsgoff | UB1 | ptr out opt |  |
| dpulsgofl | UB4 | in opt |  |
| dpulsoparm | struct 431 | ptr out opt array |  |
| dpulsoparml | UB2 | ptr out opt |  |
| dpulso4 | UB4 | ptr out opt array |  |
| dpulso4l | UB2 | ptr out opt |  |

## 145 (0x91) AQ_ARRAY

Native descriptor `pieaqxa`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqxaqi | struct 344 | ptr in opt |  |
| aqxaqil | SWORD | opt |  |
| aqxrflg | UB4 | in opt |  |
| aqxaqo | struct 496 | ptr out opt array |  |
| aqxaqol | UB4 | ptr out opt |  |
| aqxaqopt | SWORD | in opt |  |
| aqxiters | UB4 | ptr in out opt |  |
| aqxshr | UB4 | in opt | 16 |

## 148 (0x94)

Native descriptor `pietsm`.

| field | type | attributes | min ver |
|---|---|---|---|
| tsmdbn | CHR | ptr in out opt |  |
| tsmdbl | UB4 | scalar |  |
| tsmseq | UB4 | in opt |  |
| tsmopt | UB4 | in out opt |  |

## 150 (0x96) TSM_AUTH

Native descriptor `pietsm`.

| field | type | attributes | min ver |
|---|---|---|---|
| tsmdbn | CHR | ptr in out opt |  |
| tsmdbl | UB4 | scalar |  |
| tsmseq | UB4 | in opt |  |
| tsmopt | UB4 | in out opt |  |

## 151 (0x97) TSM_CLEANUP

Native descriptor `pietsm`.

| field | type | attributes | min ver |
|---|---|---|---|
| tsmdbn | CHR | ptr in out opt |  |
| tsmdbl | UB4 | scalar |  |
| tsmseq | UB4 | in opt |  |
| tsmopt | UB4 | in out opt |  |

## 152 (0x98) SET_SCHEMA

Native descriptor `piescs`.

| field | type | attributes | min ver |
|---|---|---|---|
| scsschema | CHR | ptr in opt |  |
| scsschemal | UB4 | opt |  |

## 154 (0x9a) KEYVAL

Native descriptor `piekva`.

| field | type | attributes | min ver |
|---|---|---|---|
| kvansp | CHR | ptr in |  |
| kvanspl | UB4 | in |  |
| kvaivl | struct 407 | ptr in opt |  |
| kvaivn | UB4 | scalar |  |
| kvanfl | UB2 | in |  |
| kvanxt | UB1 | ptr opt |  |

## 159 (0x9f) XSTREAM_IN

Native descriptor `pieknlpis`.

| field | type | attributes | min ver |
|---|---|---|---|
| knlpisstrmnm | CHR | ptr in opt |  |
| knlpisstrmnml | UB4 | in opt |  |
| knlpisqowner | CHR | ptr in opt |  |
| knlpisqownerl | UB4 | in opt |  |
| knlpisqname | CHR | ptr in opt |  |
| knlpisqnamel | UB4 | in opt |  |
| knlpisops | UB4 | scalar |  |
| knlpisflgs | UB4 | scalar |  |
| knlpistrc | UB4 | scalar |  |
| knlpisappnm | CHR | ptr out opt |  |
| knlpisappnmal | UB4 | opt |  |
| knlpisappnml | UB2 | ptr out opt |  |
| knlpisoldscn | UB1 | ptr out opt |  |
| knlpisoldscnal | UB4 | opt |  |
| knlpisoldscnl | UB4 | ptr out opt |  |
| knlpiscsid | UB2 | ptr in out opt |  |
| knlpisncsid | UB2 | ptr in out opt |  |
| knlpissplwmscn | UB1 | ptr out opt |  |
| knlpissplwmscnal | UB4 | opt |  |
| knlpissplwmscnl | UB4 | ptr out opt |  |
| knlpisoldtime | UB4 | ptr out opt |  |
| knlpisspltime | UB4 | ptr out opt |  |
| knlpisdbname | CHR | ptr in opt |  |
| knlpisdbnamel | UB4 | in opt |  |
| knlpis_proc_pos | UB1 | ptr out opt | 6 |
| knlpis_proc_posal | UB4 | opt | 6 |
| knlpis_proc_posl | UB2 | ptr out opt | 6 |
| knlpis_maxenq_pos | UB1 | ptr out opt | 6 |
| knlpis_maxenq_posal | UB4 | opt | 6 |
| knlpis_maxenq_posl | UB2 | ptr out opt | 6 |
| knlpismaxcchsz | UB4 | scalar | 6 |
| knlpissvrtrace | UB4 | ptr out opt | 6 |
| knlpis_rcv_flgs | UB4 | ptr out opt | 6 |
| knlpis_apply_objno | UB4 | ptr out opt | 6 |
| knlpis_xin_svrnm | CHR | ptr in opt | 6 |
| knlpis_xin_svrnml | UB4 | in opt | 6 |

## 160 (0xa0) AQ_REPLAY

Native descriptor `pieaqr`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqrqnm | CHR | ptr in opt |  |
| aqrqnl | SWORD | opt |  |
| aqrsnm | CHR | ptr in opt |  |
| aqrsnml | SWORD | opt |  |
| aqrsaddr | CHR | ptr in opt |  |
| aqrsaddrl | SWORD | opt |  |
| aqrsprot | UB1 | opt |  |
| aqrattr | UB4 | opt |  |
| aqrcor | CHR | ptr out opt |  |
| aqrcorl | SWORD | opt |  |
| aqrcorrl | UB2 | ptr out opt |  |
| aqrop | UB4 | opt |  |

## 161 (0xa1) TSM_PREPARE

Native descriptor `piesscr`.

| field | type | attributes | min ver |
|---|---|---|---|
| sscrmode | UB4 | in opt |  |
| sscrloc | UB1 | ptr in opt |  |
| sscrlocl | UB4 | scalar |  |
| sscrdir | UB1 | ptr in opt |  |
| sscrdirl | UB4 | scalar |  |

## 162 (0xa2) SESSION_GET

Native descriptor `piesessget`.

| field | type | attributes | min ver |
|---|---|---|---|
| sessgetokv | struct 431 | ptr out opt array |  |
| sessgetokvn | UB2 | ptr out opt |  |
| sessgetflags | UB4 | ptr out |  |
| sessgetiflags | UB2 | in opt | 8 |
| sessgetrettag | UB1 | ptr out opt array | 8 |
| sessgetrettaglen | UB2 | ptr out opt | 8 |

## 163 (0xa3) SESSION_RELEASE

Native descriptor `piesessrls`.

| field | type | attributes | min ver |
|---|---|---|---|
| sessrlstag | CHR | ptr in opt |  |
| sessrlstaglen | SWORD | scalar |  |
| sessrlsmode | UB4 | in opt |  |

## 170 (0xaa) PLSQL_RPC

Native descriptor `piekecpp`.

| field | type | attributes | min ver |
|---|---|---|---|
| kecppsch | CHR | ptr in opt |  |
| kecppshl | UB4 | in opt |  |
| kecpppkg | CHR | ptr in opt |  |
| kecpppkl | UB4 | in opt |  |
| kecppprc | CHR | ptr in opt |  |
| kecppprl | UB4 | in opt |  |
| kecpptsp | 12 | ptr in opt |  |
| kecpptsl | UB4 | in opt |  |
| kecpparg | struct 581 | ptr in opt |  |
| kecppnar | UB4 | in opt |  |
| kecppuep | UB2 | in opt |  |
| kecppflg | UB1 | in opt |  |
| kecppret | UB1 | in opt |  |

## 171 (0xab) XSTREAM_OUT

Native descriptor `pieknlttcxa`.

| field | type | attributes | min ver |
|---|---|---|---|
| knlttcxa_strmnm | CHR | ptr in opt |  |
| knlttcxa_strmnml | UB4 | in opt |  |
| knlttcxa_ops | UB4 | scalar |  |
| knlttcxa_flgs | UB4 | scalar |  |
| knlttcxa_trc | UB4 | scalar |  |
| knlttcxa_csid | UB2 | ptr in out opt |  |
| knlttcxa_ncsid | UB2 | ptr in out opt |  |
| knlttcxa_clnt_pos | UB1 | ptr in opt |  |
| knlttcxa_clnt_posl | UB4 | in opt |  |
| knlttcxa_ack_intvl | UB4 | scalar |  |
| knlttcxa_idle_tmout | UB4 | scalar |  |
| knlttcxa_svr_trace | UB4 | ptr out opt |  |
| knlttcxa_svrlwm_pos | UB1 | ptr out opt |  |
| knlttcxa_svrlwm_posal | UB4 | opt |  |
| knlttcxa_svrlwm_posl | UB2 | ptr out opt |  |
| knlttcxa_svr_flgs | UB4 | ptr out opt |  |
| knlttcxa_old_scn | UB1 | ptr in out opt |  |
| knlttcxa_old_scnal | UB4 | opt |  |
| knlttcxa_old_scnl | UB2 | ptr out opt |  |

## 176 (0xb0) OSESSSTATE

Native descriptor `piekpdssSessionStateOps`.

| field | type | attributes | min ver |
|---|---|---|---|
| flags | UB8 | in opt |  |

## 177 (0xb1) OAPPCONTREPLAY

Native descriptor `piekpdxcAppContReplay`.

| field | type | attributes | min ver |
|---|---|---|---|
| replayCtxts | struct 613 | ptr in opt |  |
| nReplayCtxts | UB4 | in opt |  |
| flags | UB4 | in opt |  |

## 184 (0xb8) OAQENQ

Native descriptor `pieaqenq`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqenqqnm | CHR | ptr in |  |
| aqenqqnml | SWORD | in |  |
| aqenqmsgprop | struct 462 | in opt |  |
| aqenqopts | SWORD | in opt |  |
| aqenqjmsprop | struct 628 | in opt |  |
| aqenqtoid | UB1 | ptr in opt |  |
| aqenqtoidl | SWORD | opt |  |
| aqenqver | UB2 | in opt |  |
| aqepay | struct 74 | ptr in opt |  |
| aqenqraw | UB1 | ptr in opt |  |
| aqenqrawl | UB4 | opt |  |
| aqenqflg | SB4 | opt |  |
| aqenqmsgid | UB1 | ptr out opt |  |
| aqenqmsgidl | SWORD | opt |  |
| aqenqepayjson | struct 119 | ptr in opt | 14 |

## 185 (0xb9) OAQDEQ

Native descriptor `pieaqdeq`.

| field | type | attributes | min ver |
|---|---|---|---|
| aqdeqqnm | CHR | ptr in |  |
| aqdeqqnml | SWORD | in |  |
| aqdeqcnm | CHR | ptr in opt |  |
| aqdeqcnml | SWORD | opt |  |
| aqdeqsmi | UB1 | ptr in opt |  |
| aqdeqsmil | SWORD | opt |  |
| aqdeqcor | CHR | ptr in opt |  |
| aqdeqcorl | SWORD | opt |  |
| aqdeqopts | UB4 | opt |  |
| aqdeqwait | SB4 | opt |  |
| aqdeqcnd | CHR | ptr in opt |  |
| aqdeqcndl | SWORD | opt |  |
| aqdeqtoi | UB1 | ptr in opt |  |
| aqdeqtoil | SWORD | opt |  |
| aqdeqver | UB2 | in opt |  |
| aqdeqmp | struct 462 | ptr out opt array |  |
| aqdeqmpl | UB2 | ptr out opt |  |
| aqdeqpay | struct 74 | ptr out opt |  |
| aqdeqmsi | UB1 | ptr out opt |  |
| aqdeqmsil | SWORD | opt |  |
| aqdeqflg | UB4 | opt |  |
| aqdeqrpay | UB1 | ptr out opt array |  |
| aqdeqrpayl | UB4 | ptr out opt |  |
| aqdeqjmsprop | struct 628 | ptr out opt array |  |
| aqdeqjmspropl | UB2 | ptr out opt |  |
| aqdeqpayjson | struct 119 | ptr out opt | 14 |
| aqdeqshr | UB4 | in opt | 16 |

## 186 (0xba) OAQEMNDEQ

Native descriptor `piekpdnrdeq`.

| field | type | attributes | min ver |
|---|---|---|---|
| kpdnrdeqcid | CHR | ptr in |  |
| kpdnrdeqcidl | SWORD | in |  |
| kpdnrdeqop | UB1 | in |  |
| kpdnrdeqack | struct 630 | ptr in |  |
| kpdnrdeqackl | UB4 | in opt |  |

## 189 (0xbd) OCHUNKCTL

Native descriptor `piekpdxshChunkCtl`.

| field | type | attributes | min ver |
|---|---|---|---|
| type | UB4 | scalar |  |
| fn | CHR | ptr in opt |  |
| fnl | UB4 | scalar |  |
| dfn | CHR | ptr in opt |  |
| dfnl | UB4 | scalar |  |
| flags | UB4 | opt |  |
| chunk | UB4 | opt |  |

## 190 (0xbe) OCHUNKINFO

Native descriptor `piekpdxshChunkInfo`.

| field | type | attributes | min ver |
|---|---|---|---|
| key | CHR | ptr in opt |  |
| keyl | UB4 | opt |  |
| chunkName | CHR | ptr in opt |  |
| chunkNamel | UB4 | opt |  |
| sgKey | CHR | ptr in opt |  |
| sgKeyl | UB4 | opt |  |
| flags | UB4 | opt |  |

## 191 (0xbf) OCLFEATURES

Native descriptor `piekpdxft`.

| field | type | attributes | min ver |
|---|---|---|---|
| kpdxftval | CHR | ptr in |  |
| kpdxftvall | UB4 | in |  |
| kpdxftflg | UB8 | in opt |  |

# Nested structures

## struct 344 `pieaqi`

| field | type | attributes | min ver |
|---|---|---|---|
| aqiqnm | CHR | array |  |
| aqiqnl | SWORD | scalar |  |
| aqimpr | struct 462 | scalar |  |
| aqirec | struct 431 | array |  |
| aqirel | SWORD | scalar |  |
| aqicnm | CHR | array |  |
| aqicnl | SWORD | scalar |  |
| aqimod | SB4 | scalar |  |
| aqinav | SB4 | scalar |  |
| aqivis | SB4 | scalar |  |
| aqiwai | SB4 | scalar |  |
| aqismi | UB1 | array |  |
| aqisml | SWORD | scalar |  |
| aqicor | CHR | array |  |
| aqicol | SWORD | scalar |  |
| aqicnd | CHR | array | 1 |
| aqicdl | SWORD | scalar | 1 |
| aqiext | struct 431 | array | 1 |
| aqiexl | SWORD | scalar | 1 |
| aqirmi | UB1 | array |  |
| aqirml | SWORD | scalar |  |
| aqiseq | SB4 | scalar |  |
| aqitoi | UB1 | array |  |
| aqitol | SWORD | scalar |  |
| aqiver | UB2 | scalar |  |
| aqipay | struct 74 | array |  |
| aqipal | SWORD | scalar |  |
| aqiraw | UB1 | array |  |
| aqiral | UB4 | scalar |  |
| aqiarl | UB4 | scalar |  |
| aqiflg | UB4 | scalar |  |
| aqiex2 | struct 431 | array |  |
| aqie2l | SWORD | scalar |  |
| aqissn | UB1 | array |  |
| aqilss | SWORD | scalar |  |

## struct 407 `piekval`

| field | type | attributes | min ver |
|---|---|---|---|
| kvalky | CHR | array |  |
| kvalkyl | SWORD | scalar |  |
| kvalvl | CHR | array |  |
| kvalvll | SWORD | scalar |  |
| kvalflg | UB4 | scalar |  |

## struct 417 `piedsyl`

| field | type | attributes | min ver |
|---|---|---|---|
| type_kpcdsl | UB1 | scalar |  |
| array_kpcdsl | struct 458 | array |  |
| num_kpcdsl | UB2 | scalar |  |

## struct 420 `piedsyp`

| field | type | attributes | min ver |
|---|---|---|---|
| name_kpcdsp | CHR | array |  |
| namel_kpcdsp | UB2 | scalar |  |
| ovl_kpcdsp | UB2 | scalar |  |
| arglist_kpcdsp | struct 458 | array |  |
| arglistl_kpcdsp | UB1 | scalar |  |

## struct 421 `piedsyf`

| field | type | attributes | min ver |
|---|---|---|---|
| name_kpcdsf | CHR | array |  |
| namel_kpcdsf | UB2 | scalar |  |
| ovl_kpcdsf | UB2 | scalar |  |
| arglist_kpcdsf | struct 458 | array |  |
| arglistl_kpcdsf | UB1 | scalar |  |

## struct 422 `piedsyk`

| field | type | attributes | min ver |
|---|---|---|---|
| subprgs_kpcdsk | struct 458 | array |  |
| subprgl_kpcdsk | UB1 | scalar |  |
| types_kpcdsk | struct 458 | array | 7 |
| typesl_kpcdsk | UB2 | scalar | 7 |

## struct 423 `piedsyy`

| field | type | attributes | min ver |
|---|---|---|---|
| objid_kpcdsy | UB4 | scalar |  |
| schnm_kpcdsy | CHR | array |  |
| schnml_kpcdsy | UB2 | scalar |  |
| name_kpcdsy | CHR | array |  |
| namel_kpcdsy | UB2 | scalar |  |
| link_kpcdsy | CHR | array |  |
| linkl_kpcdsy | UB2 | scalar |  |

## struct 424 `piedsyq`

| field | type | attributes | min ver |
|---|---|---|---|
| objid_kpcdsq | UB4 | scalar |  |
| min_kpcdsq | UB1 | array |  |
| minl_kpcdsq | UB2 | scalar |  |
| max_kpcdsq | UB1 | array |  |
| maxl_kpcdsq | UB2 | scalar |  |
| incr_kpcdsq | UB1 | array |  |
| incrl_kpcdsq | UB2 | scalar |  |
| cache_kpcdsq | UB1 | array |  |
| cachel_kpcdsq | UB2 | scalar |  |
| order_kpcdsq | UB1 | scalar |  |
| hwm_kpcdsq | UB1 | array |  |
| hwml_kpcdsq | UB2 | scalar |  |

## struct 425 `piedsyc`

| field | type | attributes | min ver |
|---|---|---|---|
| size_kpcdsc | UB2 | scalar |  |
| dty_kpcdsc | UB2 | scalar |  |
| name_kpcdsc | CHR | array |  |
| namel_kpcdsc | UB2 | scalar |  |
| precision_kpcdsc | UB1 | scalar |  |
| scale_kpcdsc | SB1 | scalar |  |
| isnull_kpcdsc | UB1 | scalar |  |
| typsch_kpcdsc | CHR | array |  |
| typschl_kpcdsc | UB2 | scalar |  |
| typnm_kpcdsc | CHR | array |  |
| typnml_kpcdsc | UB2 | scalar |  |
| ref_kpcdsc | UB1 | array |  |
| refl_kpcdsc | UB1 | scalar |  |
| charsetid_kpcdsc | UB2 | scalar |  |
| charsetform_kpcdsc | UB1 | scalar |  |
| xschnm_kpcdsc | CHR | array | 2 |
| xschnml_kpcdsc | UB2 | scalar | 2 |
| xelenm_kpcdsc | CHR | array | 2 |
| xelenml_kpcdsc | UB2 | scalar | 2 |
| xsqlsch_kpcdsc | CHR | array | 2 |
| xsqlschl_kpcdsc | UB2 | scalar | 2 |
| xsqlnm_kpcdsc | CHR | array | 2 |
| xsqlnml_kpcdsc | UB2 | scalar | 2 |
| flags_kpcdsc | UB2 | scalar | 3 |
| binxml_kpcdsc | UB1 | scalar | 5 |
| dim_name_kpcdsc | CHR | array | 8 |
| dim_namel_kpcdsc | UB2 | scalar | 8 |
| hr_name_kpcdsc | CHR | array | 8 |
| hr_namel_kpcdsc | UB2 | scalar | 8 |
| role_kpcdsc | CHR | array | 8 |
| rolel_kpcdsc | UB2 | scalar | 8 |
| xmlprops_kpcdsc | UB4 | scalar | 14 |

## struct 426 `piedsya`

| field | type | attributes | min ver |
|---|---|---|---|
| pos_kpcdsa | UB2 | scalar |  |
| size_kpcdsa | UB4 | scalar |  |
| dty_kpcdsa | UB2 | scalar |  |
| name_kpcdsa | CHR | array |  |
| namel_kpcdsa | UB2 | scalar |  |
| precision_kpcdsa | UB1 | scalar |  |
| scale_kpcdsa | SB1 | scalar |  |
| level_kpcdsa | UB2 | scalar |  |
| radix_kpcdsa | UB1 | scalar |  |
| iomode_kpcdsa | UB1 | scalar |  |
| isnull_kpcdsa | UB1 | scalar |  |
| def_kpcdsa | UB1 | scalar |  |
| charsetid_kpcdsa | UB2 | scalar |  |
| charsetform_kpcdsa | UB1 | scalar |  |
| typsch_kpcdsa | CHR | array |  |
| typschl_kpcdsa | UB2 | scalar |  |
| typnm_kpcdsa | CHR | array |  |
| typnml_kpcdsa | UB2 | scalar |  |
| typsubn_kpcdsa | CHR | array |  |
| typsubnl_kpcdsa | UB2 | scalar |  |
| link_kpcdsa | CHR | array |  |
| linkl_kpcdsa | UB2 | scalar |  |
| ref_kpcdsa | UB1 | array |  |
| refl_kpcdsa | UB1 | scalar |  |
| arglist_kpcdsa | struct 458 | array |  |
| arglistl_kpcdsa | UB1 | scalar |  |

## struct 429 `piedsyty`

| field | type | attributes | min ver |
|---|---|---|---|
| objid_kpcdsty | UB4 | scalar |  |
| ref_kpcdsty | UB1 | array |  |
| refl_kpcdsty | UB1 | scalar |  |
| attr_kpcdsty | struct 458 | array |  |
| attrnl_kpcdsty | UB1 | scalar |  |
| num_attr_kpcdsty | UB2 | scalar |  |
| meth_kpcdsty | struct 458 | array |  |
| methnl_kpcdsty | UB1 | scalar |  |
| num_meth_kpcdsty | UB2 | scalar |  |
| map_kpcdsty | struct 458 | array |  |
| mapnl_kpcdsty | UB1 | scalar |  |
| order_kpcdsty | struct 458 | array |  |
| ordernl_kpcdsty | UB1 | scalar |  |

## struct 431 `piekv`

| field | type | attributes | min ver |
|---|---|---|---|
| kpdkvcv | CHR | array |  |
| kpdkvcl | UB2 | scalar |  |
| kpdkvbv | UB1 | array |  |
| kpdkvbl | UB2 | scalar |  |
| kpdkvk | UB2 | scalar |  |

## struct 455 `piekpdnr`

| field | type | attributes | min ver |
|---|---|---|---|
| kpdnrns | UB4 | scalar |  |
| kpdnrnm | CHR | array |  |
| kpdnrnl | UB4 | scalar |  |
| kpdnrcx | UB1 | array |  |
| kpdnrcl | UB4 | scalar |  |
| kpdnrty | UB4 | scalar |  |
| kpdnrqos | UB4 | scalar | 4 |
| kpdnrpaycb | CHR | array | 4 |
| kpdnrpaycbl | UB2 | scalar | 4 |
| kpdnrtmout | UB4 | scalar | 4 |
| kpdnrnse | struct 0 | scalar | 4 |
| kpdnrgrpcla | UB1 | scalar | 5 |
| kpdnrgrpval | UB4 | scalar | 5 |
| kpdnrgrptyp | UB1 | scalar | 5 |
| kpdnrgrpstatim | struct 181 | array | 5 |
| kpdnrgrprepcnt | SB4 | scalar | 5 |
| kpdnrregid | UB8 | scalar | 5 |

## struct 456 `piedsyd`

| field | type | attributes | min ver |
|---|---|---|---|
| csid_kpcdsd | UB2 | scalar |  |
| ncsid_kpcdsd | UB2 | scalar |  |
| ver_kpcdsd | CHR | array |  |
| verl_kpcdsd | UB2 | scalar |  |
| sch_kpcdsd | struct 458 | array |  |
| schl_kpcdsd | UB2 | scalar |  |
| procl_kpcdsd | UB4 | scalar |  |
| coll_kpcdsd | UB4 | scalar |  |
| ccb_kpcdsd | UB1 | scalar |  |
| catl_kpcdsd | UB4 | scalar |  |
| cloc_kpcdsd | UB1 | scalar |  |
| savp_kpcdsd | UB1 | scalar |  |
| nowt_kpcdsd | UB1 | scalar |  |
| addl_kpcdsd | UB1 | scalar |  |
| lmode_kpcdsd | UB1 | scalar |  |

## struct 457 `piedsys`

| field | type | attributes | min ver |
|---|---|---|---|
| obj_kpcdss | struct 458 | array |  |
| objl_kpcdss | UB2 | scalar |  |

## struct 458 `piedsyr`

| field | type | attributes | min ver |
|---|---|---|---|
| header_kpcds | struct 459 | array |  |
| headerl_kpcds | UB1 | scalar |  |
| env_kpcds | UB4 | array |  |
| envl_kpcds | UB1 | scalar |  |
| con_kpcds | UB1 | scalar |  |
| list_kpcds | struct 417 | array |  |
| listl_kpcds | UB1 | scalar |  |
| table_kpcds | struct 460 | array |  |
| tablel_kpcds | UB1 | scalar |  |
| view_kpcds | struct 461 | array |  |
| viewl_kpcds | UB1 | scalar |  |
| proc_kpcds | struct 420 | array |  |
| procl_kpcds | UB1 | scalar |  |
| func_kpcds | struct 421 | array |  |
| funcl_kpcds | UB1 | scalar |  |
| pkg_kpcds | struct 422 | array |  |
| pkgl_kpcds | UB1 | scalar |  |
| synonym_kpcds | struct 423 | array |  |
| synl_kpcds | UB1 | scalar |  |
| column_kpcds | struct 425 | array |  |
| coll_kpcds | UB1 | scalar |  |
| argument_kpcds | struct 426 | array |  |
| argl_kpcds | UB1 | scalar |  |
| seq_kpcds | struct 424 | array |  |
| seql_kpcds | UB1 | scalar |  |
| type_kpcds | struct 429 | array |  |
| typel_kpcds | UB1 | scalar |  |
| schema_kpcds | struct 457 | array |  |
| schemal_kpcds | UB1 | scalar |  |
| database_kpcds | struct 456 | array |  |
| databasel_kpcds | UB1 | scalar |  |
| rule_kpcds | struct 0 | array | 3 |
| rulel_kpcds | UB1 | scalar | 3 |
| rs_kpcds | struct 0 | array | 3 |
| rsl_kpcds | UB1 | scalar | 3 |
| ec_kpcds | struct 0 | array | 3 |
| ecl_kpcds | UB1 | scalar | 3 |
| ta_kpcds | struct 0 | array | 3 |
| tal_kpcds | UB1 | scalar | 3 |
| vt_kpcds | struct 0 | array | 3 |
| vtl_kpcds | UB1 | scalar | 3 |
| nv_kpcds | struct 0 | array | 3 |
| nvl_kpcds | UB1 | scalar | 3 |
| hier_kpcds | struct 0 | array | 8 |
| hier_len_kpcds | UB1 | scalar | 8 |
| hr_cube_kpcds | struct 0 | array | 8 |
| hr_cube_len_kpcds | UB1 | scalar | 8 |

## struct 459 `piedsyh`

| field | type | attributes | min ver |
|---|---|---|---|
| type_kpcdsh | UB1 | scalar |  |
| time_kpcdsh | UB1 | array |  |
| timel_kpcdsh | UB2 | scalar |  |
| flag_kpcdsh | UB4 | scalar |  |
| schema_kpcdsh | CHR | array |  |
| schemal_kpcdsh | UB2 | scalar |  |
| name_kpcdsh | CHR | array |  |
| namel_kpcdsh | UB2 | scalar |  |
| id_kpcdsh | UB4 | scalar |  |

## struct 460 `piedsyt`

| field | type | attributes | min ver |
|---|---|---|---|
| objid_kpcdst | UB4 | scalar |  |
| ref_kpcdst | UB1 | array |  |
| refl_kpcdst | UB1 | scalar |  |
| collst_kpcdst | struct 458 | array |  |
| collstl_kpcdst | UB1 | scalar |  |
| num_cols_kpcdst | UB2 | scalar |  |
| tsn_kpcdst | SWORD | scalar |  |
| rdba_kpcdst | UB4 | scalar |  |
| clustered_kpcdst | UB1 | scalar |  |
| partitioned_kpcdst | UB1 | scalar |  |
| index_only_kpcdst | UB1 | scalar |  |
| temp_kpcdst | UB1 | scalar |  |
| duration_kpcdst | UB2 | scalar |  |
| typsch_kpcdst | CHR | array |  |
| typschl_kpcdst | UB2 | scalar |  |
| typnm_kpcdst | CHR | array |  |
| typnml_kpcdst | UB2 | scalar |  |
| typed_kpcdst | UB1 | scalar |  |
| xschnm_kpcdst | CHR | array | 2 |
| xschnml_kpcdst | UB2 | scalar | 2 |
| xelenm_kpcdst | CHR | array | 2 |
| xelenml_kpcdst | UB2 | scalar | 2 |
| xsqlsch_kpcdst | CHR | array | 2 |
| xsqlschl_kpcdst | UB2 | scalar | 2 |
| xsqlnm_kpcdst | CHR | array | 2 |
| xsqlnml_kpcdst | UB2 | scalar | 2 |
| external_kpcdst | UB1 | scalar | 3 |
| flags_kpcdst | UB4 | scalar | 3 |
| tabenc_kpcdst | struct 539 | array | 4 |
| tabencl_kpcdst | UB1 | scalar | 4 |
| binxml_kpcdst | UB1 | scalar | 5 |
| xmlprops_kpcdst | UB4 | scalar | 14 |

## struct 461 `piedsyv`

| field | type | attributes | min ver |
|---|---|---|---|
| objid_kpcdsv | UB4 | scalar |  |
| ref_kpcdsv | UB1 | array |  |
| refl_kpcdsv | UB1 | scalar |  |
| collst_kpcdsv | struct 458 | array |  |
| collstl_kpcdsv | UB1 | scalar |  |
| num_cols_kpcdsv | UB2 | scalar |  |
| typsch_kpcdsv | CHR | array |  |
| typschl_kpcdsv | UB2 | scalar |  |
| typnm_kpcdsv | CHR | array |  |
| typnml_kpcdsv | UB2 | scalar |  |
| typed_kpcdsv | UB1 | scalar |  |
| xschnm_kpcdsv | CHR | array | 2 |
| xschnml_kpcdsv | UB2 | scalar | 2 |
| xelenm_kpcdsv | CHR | array | 2 |
| xelenml_kpcdsv | UB2 | scalar | 2 |
| xsqlsch_kpcdsv | CHR | array | 2 |
| xsqlschl_kpcdsv | UB2 | scalar | 2 |
| xsqlnm_kpcdsv | CHR | array | 2 |
| xsqlnml_kpcdsv | UB2 | scalar | 2 |
| binxml_kpcdsv | UB1 | scalar | 5 |
| xmlprops_kpcdsv | UB4 | scalar | 14 |

## struct 462 `pieaqm`

| field | type | attributes | min ver |
|---|---|---|---|
| aqmpri | SB4 | scalar |  |
| aqmdel | SB4 | scalar |  |
| aqmexp | SB4 | scalar |  |
| aqmcor | CHR | array |  |
| aqmcol | SWORD | scalar |  |
| aqmatt | SB4 | scalar |  |
| aqmeqn | CHR | array |  |
| aqmeql | SWORD | scalar |  |
| aqmsta | SB4 | scalar |  |
| aqmeqt | 12 | array |  |
| aqmetl | SWORD | scalar |  |
| aqmeti | CHR | array | 3 |
| aqmetil | SWORD | scalar | 3 |
| aqmext | struct 431 | array |  |
| aqmexl | SWORD | scalar |  |
| aqmupr | struct 74 | array | 3 |
| aqmupl | SWORD | scalar | 3 |
| aqmcsn | UB4 | scalar | 3 |
| aqmdsn | UB4 | scalar | 3 |
| aqmflg | UB4 | scalar | 4 |
| aqmshr | UB4 | scalar | 16 |

## struct 496 `pieaqo`

| field | type | attributes | min ver |
|---|---|---|---|
| aqompr | struct 462 | array |  |
| aqompl | UB2 | scalar |  |
| aqorec | struct 431 | array |  |
| aqorel | UB2 | scalar |  |
| aqopay | struct 74 | array |  |
| aqopll | UB2 | scalar |  |
| aqomsi | UB1 | array |  |
| aqomsl | SWORD | scalar |  |
| aqoext | struct 431 | array |  |
| aqoexl | UB2 | scalar |  |
| aqoack | UB1 | array |  |
| aqolac | UB2 | scalar |  |

## struct 535 `piekpnns`

| field | type | attributes | min ver |
|---|---|---|---|
| kpnnsd | UB2 | scalar |  |
| kpnnsu.cn_kpnnsu | struct 536 | scalar | 4 |

## struct 536 `piekpncn`

| field | type | attributes | min ver |
|---|---|---|---|
| kpncnregid | UB4 | scalar | 4 |

## struct 539 `piekze`

| field | type | attributes | min ver |
|---|---|---|---|
| kztenflg | UB2 | scalar |  |
| kztenaln | UB4 | scalar |  |
| kztenalb | CHR | array |  |
| kztenall | SWORD | scalar |  |
| kztenhsn | UB4 | scalar |  |
| kztenhsb | CHR | array |  |
| kztenhsl | SWORD | scalar |  |

## struct 581 `piekecpa`

| field | type | attributes | min ver |
|---|---|---|---|
| kecpapos | UB2 | opt |  |
| kecpadty | UB2 | opt |  |
| kecpamod | UB2 | opt |  |
| kecpavnm | CHR | ptr opt array |  |
| kecpavnl | UB4 | opt |  |
| kecpasch | CHR | ptr opt array |  |
| kecpashl | UB4 | opt |  |
| kecpaobj | CHR | ptr opt array |  |
| kecpaobl | UB4 | opt |  |
| kecpatyn | CHR | ptr opt array |  |
| kecpatyl | UB4 | opt |  |
| kecpabfp | UB1 | ptr opt array |  |
| kecpaacl | UB4 | opt |  |
| kecpabmx | UB4 | opt |  |
| kecpatds | UB1 | ptr opt array |  |
| kecpatdl | UB4 | opt |  |
| kecpacds | SB4 | ptr opt array |  |
| kecpacdl | UB4 | opt |  |
| kecpaflg | UB2 | opt |  |
| kecpannu | UB1 | opt |  |
| kecpacsf | UB1 | opt |  |
| kecpacsi | UB2 | opt |  |

## struct 585 `piekpngn`

| field | type | attributes | min ver |
|---|---|---|---|
| kpngnregid | UB8 | scalar | 5 |
| kpngnnos | CHR | array | 7 |
| kpngnnosl | SWORD | scalar | 7 |

## struct 613 `piekptUB1Array`

| field | type | attributes | min ver |
|---|---|---|---|
| bytes_kptUB1Array | UB1 | array |  |
| len_kptUB1Array | UB4 | scalar |  |

## struct 624 `piekpdnrgnc`

| field | type | attributes | min ver |
|---|---|---|---|
| kpdnrgnclsn | CHR | array |  |
| kpdnrgnclsnl | UB4 | scalar |  |

## struct 625 `piekpdnrri`

| field | type | attributes | min ver |
|---|---|---|---|
| kpdnrrinm | CHR | array |  |
| kpdnrrinml | UB4 | scalar |  |

## struct 628 `pieaqjms`

| field | type | attributes | min ver |
|---|---|---|---|
| aqjmshdrpcnt | UB4 | scalar |  |
| aqjmshdrprop | CHR | array |  |
| aqjmslhdrprop | SWORD | scalar |  |
| aqjmsusrprpcnt | UB4 | scalar |  |
| aqjmsuserprop | CHR | array |  |
| aqjmsluserprop | SWORD | scalar |  |
| aqjmsflags | UB2 | scalar |  |

## struct 630 `piekpdnrack`

| field | type | attributes | min ver |
|---|---|---|---|
| kpdnrackque | CHR | array |  |
| kpdnrackquel | UB4 | scalar |  |
| kpdnrackregid | UB8 | scalar |  |
| kpdnrackmid | UB1 | array |  |
| kpdnrackmidl | UB4 | scalar |  |

## struct 639 `pieuds`

| field | type | attributes | min ver |
|---|---|---|---|
| udsoac | KVAL | scalar |  |
| udsnul | UB1 | scalar |  |
| udscnl | UB1 | scalar |  |
| udscolnm | CHR | array |  |
| udscolnl | UB4 | scalar |  |
| udssnm | CHR | array |  |
| udssnl | UB4 | scalar |  |
| udstnm | CHR | array |  |
| udstnl | UB4 | scalar |  |
| udskpos | UB2 | scalar |  |
| udsflg | UB4 | scalar |  |
