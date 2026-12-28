#!/usr/bin/env python3
"""Gera a tabela do protocolo Venus e as funções da vulkan-1.dll.

Uso: gerar_vulkan.py PASTA_VENUS_PROTOCOL VK_XML

A primeira é src/venus/venus-protocol do virglrenderer (licença MIT): os
decodificadores dela dizem, campo por campo, o que o hospedeiro espera. O segundo é o
registro oficial do Vulkan (Apache-2.0 ou MIT), de onde vêm os nomes alternativos.
Requer um compilador C, que calcula a posição de cada campo.
"""
import pathlib, re, subprocess, sys, tempfile
import xml.etree.ElementTree as ET

RAIZ = pathlib.Path(__file__).resolve().parent.parent
pasta, registro = pathlib.Path(sys.argv[1]), sys.argv[2]
fonte = "\n".join(p.read_text() for p in sorted(pasta.glob("vn_protocol_renderer*.h")))
nucleo = (pasta / "vulkan_core.h").read_text()

# Funções dos cabeçalhos: nome -> corpo.
# Campos que só valem em certos casos. Nos outros o Vulkan manda ignorá-los, e o programa
# pode deixar neles um ponteiro ou um identificador sem sentido.
QUANDO = {
    ("VkWriteDescriptorSet", "pImageInfo"): "OneOf({descriptorType}, 1 << 0 | 1 << 1 | 1 << 2 | 1 << 3 | 1 << 10)",
    ("VkWriteDescriptorSet", "pTexelBufferView"): "OneOf({descriptorType}, 1 << 4 | 1 << 5)",
    ("VkWriteDescriptorSet", "pBufferInfo"): "OneOf({descriptorType}, 0xf << 6)",
    ("VkDescriptorImageInfo", "sampler"): "Known",
    ("VkDescriptorImageInfo", "imageView"): "Known",
    ("VkDescriptorSetLayoutBinding", "pImmutableSamplers"): "OneOf({descriptorType}, 1 << 0 | 1 << 1)",
    ("VkBufferCreateInfo", "queueFamilyIndexCount"): "Is({sharingMode}, 1)",
    ("VkBufferCreateInfo", "pQueueFamilyIndices"): "Is({sharingMode}, 1)",
    ("VkImageCreateInfo", "queueFamilyIndexCount"): "Is({sharingMode}, 1)",
    ("VkImageCreateInfo", "pQueueFamilyIndices"): "Is({sharingMode}, 1)",
    ("VkFramebufferCreateInfo", "pAttachments"): "Lacks({flags}, 1)",
    ("VkRenderingAttachmentInfo", "resolveImageView"): "IsNot({resolveMode}, 0)",
    ("VkGraphicsPipelineCreateInfo", "basePipelineHandle"): "Has({flags}, 4)",
    ("VkComputePipelineCreateInfo", "basePipelineHandle"): "Has({flags}, 4)",
    ("VkDeviceCreateInfo", "enabledLayerCount"): "Never",
    ("VkDeviceCreateInfo", "ppEnabledLayerNames"): "Never",
}
# Extensões fora daqui: as que trocam descritores de arquivo do Linux, e as de traçado de
# raios, cuja estrutura principal a tabela ainda não descreve.
SEM_EXTENSAO = re.compile("_fd$|dma_buf|drm|_acceleration_|_ray_|host_image_copy|tooling_info|MESA")


class Corpos(dict):
    def __missing__(self, nome):
        raise NaoAtendido("sem " + nome)


class NaoAtendido(Exception):
    pass


corpo = Corpos()
for m in re.finditer(r"^(?:static inline [\w *]+?)?(vn_\w+)\([^;{}]*\)\n\{\n(.*?)^\}", fonte, re.S | re.M):
    corpo[m[1]] = m[2]

DESPACHAVEIS = {"VkInstance", "VkPhysicalDevice", "VkDevice", "VkQueue", "VkCommandBuffer"}
ALCAS = set(re.findall(r"^/\* VK_DEFINE_(?:NON_DISPATCHABLE_)?HANDLE\((\w+)\) \*/", fonte, re.M))
LARGURA = {"uint8_t": 1, "uint16_t": 2, "uint32_t": 4, "int32_t": 4, "float": 4, "uint64_t": 8, "size_t": 8,
           "VkDeviceSize": 8, "VkDeviceAddress": 8, "VkFlags64": 8, "char": 1}
UNIOES = {
    # O valor é copiado pelos bits, qualquer que seja o membro usado.
    "VkClearColorValue": "f(0, Shape::Const(2), Elem::Blank), f(0, Shape::Fixed(4), Elem::Word(4))",
    "VkClearValue": "f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, {VkClearColorValue})",
    "VkDeviceOrHostAddressKHR": "f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))",
    "VkDeviceOrHostAddressConstKHR": "f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))",
}


ordem, indice, pendentes = [], {}, []


def numero(tipo):
    if tipo not in indice:
        indice[tipo] = len(ordem)
        ordem.append(tipo)
        pendentes.append(tipo)
    return indice[tipo]


def elemento(tipo, sufixo):
    """Elemento lido por vn_decode_TIPO+SUFIXO."""
    if tipo in ALCAS:
        return "Elem::Object" if tipo in DESPACHAVEIS else ("Elem::Id" if sufixo == "_lookup" else "Elem::New")
    if sufixo == "_partial_temp":
        return f"Elem::Partial({numero(tipo)})"
    if sufixo == "_temp":
        return f"Elem::Struct({numero(tipo)})"
    if tipo == "VkImageLayout":
        return "Elem::Layout"
    if tipo in LARGURA:
        return f"Elem::Word({LARGURA[tipo]})"
    if tipo.startswith("Vk") and ("vn_decode_uint64_t" in corpo.get("vn_decode_" + tipo, "")):
        return "Elem::Word(8)"
    if tipo.startswith("Vk"):
        return "Elem::Word(4)"
    raise NaoAtendido(tipo)


posicoes = set()


def posicao(dono, campo):
    if dono.startswith("vk"):
        return str(8 * parametros[dono][campo][0])
    posicoes.add((dono, campo))
    return f"@{dono}.{campo}@"


def tipo_do_campo(dono, campo):
    if dono.startswith("vk"):
        return parametros[dono][campo][1]
    m = re.search(r"(?:struct|union) " + dono + r" \{(.*?)\n\}", nucleo + defs, re.S)
    m = re.search(r"^\s*(.+?)\s*\b" + campo + r"(\[.*)?;", m[1], re.M)
    return m[1]


CONSTANTES = {k: int(v.rstrip("U")) for k, v in re.findall(r"#define (VK_\w+)\s+(\d+U?)\b", nucleo)}


def quantidade(texto, dono):
    v = "args" if dono.startswith("vk") else "val"
    larg = lambda c: 8 if "size_t" in tipo_do_campo(dono, c) or "VkDeviceSize" in tipo_do_campo(dono, c) else 4
    if m := re.fullmatch(r"\d+", texto):
        return f"Count::Const({texto})"
    if m := re.fullmatch(r"(?:(\d+)\*)?(VK_\w+)", texto):
        return f"Count::Const({CONSTANTES[m[2]] * int(m[1] or 1)})"
    if m := re.fullmatch(v + r"->(\w+)", texto):
        return f"Count::Field({posicao(dono, m[1])}, {larg(m[1])})"
    if m := re.fullmatch(v + r"->(\w+) / 4", texto):
        return f"Count::Quarter({posicao(dono, m[1])}, {larg(m[1])})"
    if m := re.fullmatch(r"\(" + v + r"->(\w+) \+ 31\) / 32", texto):
        return f"Count::Mask({posicao(dono, m[1])})"
    if m := re.fullmatch(r"\(args->(\w+) \? \*args->\1 : 0\)", texto):
        return f"Count::Behind({posicao(dono, m[1])}, {larg(m[1])})"
    if m := re.fullmatch(r"\(args->(\w+) \? args->\1->(\w+) : 0\)", texto):
        tipo = re.sub(r"const |\*| ", "", tipo_do_campo(dono, m[1]))
        return f"Count::Inside({posicao(dono, m[1])}, {posicao(tipo, m[2])})"
    raise NaoAtendido("quantidade " + texto)


def blocos(texto):
    """Comandos de primeiro nível; um `if {} else {}` é um só."""
    linhas, i, out = texto.split("\n"), 0, []
    while i < len(linhas):
        l = linhas[i]
        if not l.strip():
            i += 1
            continue
        if l.endswith("{"):
            j = i + 1
            while not re.match(r"    \}(?! else)", linhas[j]):
                j += 1
            out.append("\n".join(linhas[i : j + 1]))
            i = j + 1
        else:
            out.append(l)
            i += 1
    return out


def campos(texto, dono):
    """Traduz o corpo de um decodificador em campos da tabela."""
    v = "args" if dono.startswith("vk") else "val"
    out = []
    for b in blocos(texto):
        s = b.strip()
        if s.startswith("/* skip") or s.startswith(("const VkCommandTypeEXT", "VkResult ret", "size_t offset", "offset +=")):
            continue
        # Um valor no próprio lugar.
        if m := re.fullmatch(r"vn_decode_(\w+?)(_lookup|_temp|_partial_temp)?\(dec, &" + v + r"->(\w+)\);", s):
            out.append((m[3], "Shape::One", elemento(m[1], m[2] or "")))
            continue
        campo = re.search(r"(?:\(|\*\)|, |\{)" + v + r"->(\w+)(?=\)|\[|,)|" + v + r"->(\w+) = ", b)
        campo = campo and (campo[1] or campo[2])
        # Vetor no próprio lugar.
        if s.startswith("{\n"):
            campo = re.findall(v + r"->(\w+)", b)[-1]
            n = re.search(r"vn_decode_array_size\(dec, (.+)\);", b)[1]
            n = re.fullmatch(r"Count::Const\((\d+)\)", quantidade(n, dono))[1]
            m = re.search(r"vn_decode_(\w+?)_array\(dec, (?:\(\w+ \*\))?" + v, b) or re.search(r"vn_decode_(\w+?)(_temp|_partial_temp)\(dec, &", b)
            if m is None:
                raise NaoAtendido(s)
            suf = m[2] if m.lastindex == 2 else ""
            out.append((campo, f"Shape::Fixed({n})", elemento(m[1], suf)))
            continue
        campo = re.search(v + r"->(\w+) = ", b)[1]
        if s.startswith("if (vn_decode_simple_pointer(dec))"):
            primeiro = b.split("} else {")[0]
            m = re.search(r"vn_decode_(\w+?)(_lookup|_temp|_partial_temp)?\(dec, (?:\((?:const )?\w+ \*\))?" + v + r"->", primeiro)
            if m:
                e = elemento(m[1], m[2] or "")
                # Ponteiro para um objeto novo ou valor de entrada e saída.
                out.append((campo, "Shape::Ptr", e))
            elif "set_fatal" in primeiro:
                out.append((campo, "Shape::Null", "Elem::Blank"))
            else:
                out.append((campo, "Shape::Ptr", "Elem::Blank"))
            continue
        if s.startswith("if (vn_peek_array_size(dec))"):
            primeiro = b.split("    } else {")[0]
            if "string_size = vn_decode_array_size_unchecked" in primeiro and "iter_count" not in primeiro:
                out.append((campo, "Shape::Text", "Elem::Blank"))
                continue
            n = quantidade(re.search(r"(?:iter_count|array_size) = vn_decode_array_size\(dec, (.+)\);", primeiro)[1], dono)
            if "iter_count_j" in primeiro or re.search(r"\*\*\)" + v, primeiro) and "char" not in primeiro:
                raise NaoAtendido("vetor de vetores")
            if "string_size" in primeiro:
                out.append((campo, f"Shape::Texts({n})", "Elem::Blank"))
            elif "vn_decode_blob_array" in primeiro:
                out.append((campo, f"Shape::Array({n})", "Elem::Word(1)"))
            elif m := re.search(r"vn_decode_(\w+?)_array\(dec, ", primeiro):
                out.append((campo, f"Shape::Array({n})", elemento(m[1], "")))
            elif m := re.search(r"vn_decode_(\w+?)(_lookup|_temp|_partial_temp)?\(dec, &(?:\(\((?:const )?\w+ \*\))?" + v, primeiro):
                out.append((campo, f"Shape::Array({n})", elemento(m[1], m[2] or "")))
            else:
                out.append((campo, f"Shape::Array({n})", "Elem::Blank"))
            continue
        raise NaoAtendido(s[:200])
    return [f"f({posicao(dono, c)}, {f}, {e})" + quando(dono, c) for c, f, e in out]


def quando(dono, campo):
    if (dono, campo) not in QUANDO:
        return ""
    return ".when(When::" + re.sub(r"\{(\w+)\}", lambda m: posicao(dono, m[1]), QUANDO[dono, campo]) + ")"


def campos_resposta(texto, dono):
    """O mesmo para vn_encode_*_reply, do ponto de vista de quem lê a resposta."""
    out = []
    for b in blocos(re.sub(r"(    if \(vn_encode_simple_pointer.*\))\n        (.*)", r"\1 {\n        \2\n    }", texto)):
        s = b.strip()
        if s.startswith("/* skip") or "vn_encode_VkCommandTypeEXT" in s or "&args->ret" in s:
            continue
        campo = re.search(r"args->(\w+)", s)[1]
        if s.startswith("if (vn_encode_simple_pointer"):
            m = re.search(r"\n\s+vn_encode_(\w+)\(enc, args->", b)
            out.append((campo, "Shape::Ptr", elemento_resposta(m[1])))
        elif s.startswith("if (args->"):
            n = quantidade(re.search(r"vn_encode_array_size\(enc, (.+)\);", b)[1], dono)
            m = re.search(r"vn_encode_(\w+?)(_array)?\(enc, &?args->", b.split("vn_encode_array_size", 1)[1])
            out.append((campo, f"Shape::Array({n})", "Elem::Word(1)" if m[1] == "blob" else elemento_resposta(m[1])))
        else:
            raise NaoAtendido(s[:200])
    return [f"f({posicao(dono, c)}, {f}, {e})" for c, f, e in out]


def elemento_resposta(tipo):
    if tipo in ALCAS:
        return "Elem::New"
    if tipo in LARGURA or "vn_encode_" + tipo + "_self" not in corpo and "vn_replace_" + tipo + "_handle" not in corpo \
            and not re.search(r"(?:struct|union) " + tipo + r" \{", nucleo):
        return elemento(tipo, "")
    return f"Elem::Struct({numero(tipo)})"


def campos_saida(tipo):
    """Campos completos de uma estrutura que o hospedeiro só envia."""
    texto = corpo.get(f"vn_encode_{tipo}_self") or corpo.get(f"vn_encode_{tipo}")
    if texto is None:
        raise NaoAtendido(tipo)
    out, linhas = [], [l.strip() for l in texto.split("\n") if l.strip()]
    i = 0
    while i < len(linhas):
        l = linhas[i]
        if l.startswith("/* skip"):
            pass
        elif m := re.fullmatch(r"vn_encode_(\w+)\(enc, &val->(\w+)\);", l):
            out.append((m[2], "Shape::One", elemento_resposta(m[1])))
        elif m := re.fullmatch(r"vn_encode_array_size\(enc, (.+)\);", l):
            n = re.fullmatch(r"Count::Const\((\d+)\)", quantidade(m[1], tipo))[1]
            i += 1
            if linhas[i].startswith("for"):
                i += 1
            m = re.search(r"vn_encode_(\w+?)(_array)?\(enc, &?val->(\w+)", linhas[i])
            out.append((m[3], f"Shape::Fixed({n})", elemento_resposta(m[1])))
        elif l.startswith("if (val->"):
            n = quantidade(re.fullmatch(r"vn_encode_array_size\(enc, (.+)\);", linhas[i + 1])[1], tipo)
            i += 2 + linhas[i + 2].startswith("for")
            m = re.search(r"vn_encode_(\w+?)(_array)?\(enc, &?val->(\w+)", linhas[i])
            out.append((m[3], f"Shape::Array({n})", elemento_resposta(m[1])))
            while linhas[i] != "}":
                i += 1
        else:
            raise NaoAtendido(l)
        i += 1
    return [f"f({posicao(tipo, c)}, {f}, {e})" for c, f, e in out]


def corrente(tipo, sufixo):
    """Extensões aceitas em pNext."""
    texto = corpo.get(f"vn_decode_{tipo}_pnext{sufixo}_temp", "")
    return [(a, numero(b)) for a, b in re.findall(r"case (VK_\w+):\n\s+pnext = vn_cs_decoder_alloc_temp\(dec, sizeof\((\w+)\)\);", texto)
            if existe(b)]


ruins = set()


def existe(tipo):
    return tipo not in ruins


defs = (pasta / "vn_protocol_renderer_defines.h").read_text()
parametros = {}
for m in re.finditer(r"struct vn_command_(vk\w+) \{\n(.*?)\n\};", defs, re.S):
    ps = {}
    for p in re.findall(r"^\s*(.+?)\s*\b(\w+)(\[\d+\])?;", m[2], re.M):
        if p[1] == "ret":
            ps["ret"] = (None, p[0])
        else:
            ps[p[1]] = (len([k for k in ps if k != "ret"]), p[0] + ("*" if p[2] else ""))
    parametros[m[1]] = ps
codigos = {n: int(v) for n, v in re.findall(r"VK_COMMAND_TYPE_(vk\w+)_EXT = (\d+),", defs)}

# Estruturas com o que a tabela não descreve; ficam fora com quem depende delas.
while True:
    ordem, indice, pendentes, posicoes = [], {}, [], set()
    comandos, estruturas, recusados = [], {}, []
    for nome in sorted(parametros, key=lambda n: codigos[n]):
        if nome.endswith("MESA"):
            continue
        antes = len(ordem)
        try:
            pedido = campos(corpo[f"vn_decode_{nome}_args_temp"], nome)
            resposta = campos_resposta(corpo[f"vn_encode_{nome}_reply"], nome)
            usados = [int(n) for n in re.findall(r"(?:Struct|Partial)\((\d+)\)", " ".join(pedido + resposta))]
            if any(ordem[n] in ruins for n in usados):
                raise NaoAtendido("usa estrutura não atendida")
            comandos.append((nome, pedido, resposta))
        except NaoAtendido as e:
            recusados.append((nome, str(e)))
    novas = set()
    while pendentes:
        t = pendentes.pop(0)
        if t in ruins:
            estruturas[t] = ("", "", [], [])
            continue
        try:
            if t in UNIOES:
                texto = re.sub(r"\{(\w+)\}", lambda m: f"Elem::Struct({numero(m[1])})", UNIOES[t])
                estruturas[t] = (texto, texto, [], [])
                continue
            entrada = corpo.get(f"vn_decode_{t}_self_temp") or corpo.get(f"vn_decode_{t}_temp")
            if entrada is not None and "switch (tag)" in entrada:
                raise NaoAtendido("união")
            inteiro = campos(entrada, t) if entrada is not None else campos_saida(t)
            parcial = corpo.get(f"vn_decode_{t}_self_partial_temp") or corpo.get(f"vn_decode_{t}_partial_temp")
            parcial = campos(parcial, t) if parcial is not None else []
            if any(ordem[int(n)] in ruins for n in re.findall(r"(?:Struct|Partial)\((\d+)\)", " ".join(inteiro + parcial))):
                raise NaoAtendido("usa estrutura não atendida")
            estruturas[t] = (", ".join(inteiro), ", ".join(parcial), corrente(t, ""), corrente(t, "_partial"))
        except NaoAtendido as e:
            print("fora:", t, e, file=sys.stderr)
            novas.add(t)
            estruturas[t] = ("", "", [], [])
    if not novas:
        break
    ruins |= novas
for r in recusados:
    print("comando fora:", *r, file=sys.stderr)

# O compilador responde pelas posições e tamanhos.
prog = ["#define VN_PROTOCOL_RENDERER_CS_H", '#include <stdio.h>', "#include <stdbool.h>", '#include <stddef.h>', '#include "vn_protocol_renderer_defines.h"', "int main(void) {"]
prog += [f'printf("{d}.{c} %zu\\n", offsetof({d}, {c}));' for d, c in sorted(posicoes)]
prog += [f'printf("{t} %zu\\n", sizeof({t}));' for t in ordem]
stypes = sorted({a for e in estruturas.values() for l in e[2:] for a, _ in l})
prog += [f'printf("{a} %d\\n", (int){a});' for a in stypes] + ["}"]
with tempfile.TemporaryDirectory() as d:
    c = pathlib.Path(d) / "p.c"
    c.write_text("\n".join(prog))
    subprocess.run(["cc", "-w", "-I", str(pasta), str(c), "-o", d + "/p"], check=True)
    valores = dict(l.rsplit(" ", 1) for l in subprocess.run([d + "/p"], capture_output=True, text=True, check=True).stdout.splitlines())
troca = lambda t: re.sub(r"@([\w.]+)@", lambda m: valores[m[1]], t)

versao = re.search(r"#define VK_HEADER_VERSION (\d+)", nucleo)[1]
CABECALHO = f"""// Gerado por ferramentas/gerar_vulkan.py. Não edite.
// Derivado do protocolo Venus do virglrenderer (Copyright 2020 Google LLC, licença MIT)
// e do registro do Vulkan (Copyright The Khronos Group Inc., licença Apache-2.0 ou MIT),
// versão 1.4.{versao}.
"""
out = [CABECALHO, "use crate::codec::{Command, Count, Elem, Shape, Struct, When, f};\n"]
out.append(f"pub static STRUCTS: [Struct; {len(ordem)}] = [")
for t in ordem:
    a, b, c, d = estruturas[t]
    encadeavel = "true" if f"vn_decode_{t}_pnext_temp" in corpo or f"vn_encode_{t}_pnext" in corpo else "false"
    lista = lambda l: ", ".join(f"({valores[x]}, {n})" for x, n in l)
    out.append(f"    // {indice[t]}: {t}")
    out.append(troca(f"    Struct {{ size: {valores[t]}, chain: {encadeavel}, full: &[{a}], partial: &[{b}], "
                     f"next: &[{lista(c)}], next_partial: &[{lista(d)}] }},"))
out.append("];\n")
resultado = lambda n: {"VkResult": 4, "void": 0, None: 0, "VkDeviceAddress": 8, "VkDeviceSize": 8, "uint64_t": 8, "uint32_t": 4}[parametros[n].get("ret", (0, None))[1]]
for nome, pedido, resposta in comandos:
    c = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", nome[2:]).upper()
    out.append(troca(f"pub static {c}: Command = Command {{ op: {codigos[nome]}, returns: {resultado(nome)}, "
                     f"request: &[{', '.join(pedido)}], reply: &[{', '.join(resposta)}] }};"))
exts = re.findall(r"^\s+bool (\w+);", (pasta / "vn_protocol_renderer_info.h").read_text(), re.M)
out.append("\n/// Extensões do dispositivo que o protocolo transporta e a `vulkan-1.dll` atende.")
out.append("pub static EXTENSIONS: &[&str] = &[" + ", ".join(f'"VK_{e}"' for e in exts if not SEM_EXTENSAO.search(e)) + "];")
(RAIZ / "crates/venus/src/table.rs").write_text("\n".join(out) + "\n")

# Funções da DLL. As escritas à mão ficam em `windows/vulkan/src`.
dll = RAIZ / "windows/vulkan/src"
dll.mkdir(parents=True, exist_ok=True)
feitas = set()
for p in dll.glob("*.rs"):
    if p.name != "commands.rs":
        feitas |= set(re.findall(r'extern "system" fn (vk\w+)', p.read_text()))
nomes_alt = {}
for c in ET.parse(registro).getroot().iter("command"):
    if c.get("alias"):
        nomes_alt.setdefault(c.get("alias"), []).append(c.get("name"))


# Devolvem um resultado, mas não têm como falhar de um modo que o programa precise saber na
# hora: seguem sem esperar resposta.
SEM_ESPERA = {"vkResetCommandPool", "vkResetDescriptorPool", "vkResetFences", "vkFreeDescriptorSets"}
# Sem resposta alguma a esperar.
SEM_VOLTA = {"vkUpdateDescriptorSets", "vkTrimCommandPool", "vkResetQueryPool"}


def tipo_rust(t):
    if "*" in t or re.sub("const ", "", t) in ALCAS:
        return "u64"
    if t == "float":
        return "f32"
    if t in LARGURA:
        return {1: "u8", 2: "u16", 4: "i32" if t == "int32_t" else "u32", 8: "u64"}[LARGURA[t]]
    return "u64" if elemento(t, "") == "Elem::Word(8)" else "u32"


def cobra(n):
    n = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", n).lower()
    return n + "_" if n in {"type", "ref", "move"} else n


out = [CABECALHO, "use crate::calls::{ask, send};\nuse crate::record::record;\nuse venus::table;\n"]
exportadas = sorted(feitas)
for nome, pedido, resposta in comandos:
    if nome in feitas:
        continue
    ps = [(cobra(k), tipo_rust(v[1])) for k, v in parametros[nome].items() if k != "ret"]
    c = re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", nome[2:]).upper()
    args = ", ".join(f"{n}: {t}" for n, t in ps)
    val = ", ".join(n if t == "u64" else f"{n}.to_bits().into()" if t == "f32" else f"{n} as u64" if t == "i32" else f"{n}.into()" for n, t in ps)
    r = resultado(nome)
    if nome.startswith("vkCmd"):
        ret, chama = "", f"record(&table::{c}, &[{val}])"
    elif nome in SEM_ESPERA:
        ret, chama = " -> i32", f"send(&table::{c}, &[{val}]); 0"
    elif nome.startswith(("vkDestroy", "vkFree")) and r == 0 or nome in SEM_VOLTA:
        ret, chama = "", f"send(&table::{c}, &[{val}])"
    elif r == 0:
        ret, chama = "", f"_ = ask(&table::{c}, &[{val}])"
    else:
        ret = {4: " -> i32", 8: " -> u64"}[r]
        chama = f"ask(&table::{c}, &[{val}])" + (" as i32" if r == 4 else "")
    if chama.startswith("_"):
        chama = "{ " + chama + "; }" 
    out.append(f'#[unsafe(no_mangle)]\npub unsafe extern "system" fn {nome}({args}){ret} {{\n    // SAFETY: contrato do Vulkan.\n    unsafe {{ {chama} }}\n}}')
    exportadas.append(nome)
tabela = {}
for n in exportadas:
    for a in [n] + nomes_alt.get(n, []):
        tabela[a] = n
import collections
onde = {}
for p in dll.glob("*.rs"):
    if p.name != "commands.rs":
        for n in re.findall(r'extern "system" fn (vk\w+)', p.read_text()):
            onde[n] = p.stem
out.append("\n/// Todas as funções, em ordem alfabética, com os nomes alternativos.")
out.append("pub static NAMES: &[(&str, crate::Function)] = &[")
for a in sorted(tabela):
    n = tabela[a]
    caminho = "crate::" + ("" if onde.get(n) == "lib" else onde[n] + "::") + n if n in onde else n
    out.append(f'    ("{a}", crate::Function({caminho} as *const ())),')
out.append("];")
(dll / "commands.rs").write_text("\n".join(out) + "\n")
print(len(ordem), "estruturas,", len(comandos), "comandos,", len(tabela), "nomes")
