//! Desenha com o DirectX 12, como um jogo: um triângulo fora da tela, conferido ponto a ponto,
//! ou, com `janela`, em uma janela até ela ser fechada. `janela N` para depois de N quadros, e
//! `dxil` faz o primeiro com os sombreadores no formato dos jogos atuais.
#![no_std]
#![no_main]
extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::mem::ManuallyDrop;
use programas_windows::println;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleA;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, s};

/// Os sombreadores dos vértices e das cores, no mesmo formato.
type Sombreadores = (&'static [u8], &'static [u8]);
const DXBC: Sombreadores =
    (include_bytes!("../../sombreadores/triangulo.vs.dxbc"), include_bytes!("../../sombreadores/triangulo.ps.dxbc"));
const DXIL: Sombreadores =
    (include_bytes!("../../sombreadores/triangulo.vs.dxil"), include_bytes!("../../sombreadores/triangulo.ps.dxil"));
const FORMATO: DXGI_FORMAT = DXGI_FORMAT_R8G8B8A8_UNORM;
const FUNDO: [f32; 4] = [0.1, 0.1, 0.2, 1.0];

/// A crate `windows` a espera da biblioteca C, que estes programas não usam.
#[unsafe(no_mangle)]
unsafe extern "C" fn wcslen(p: *const u16) -> usize {
    // SAFETY: contrato de `wcslen`.
    (0..).take_while(|&i| unsafe { p.add(i).read() } != 0).count()
}

struct Placa {
    d: ID3D12Device,
    fila: ID3D12CommandQueue,
    memoria: ID3D12CommandAllocator,
    lista: ID3D12GraphicsCommandList,
    raiz: ID3D12RootSignature,
    desenho: ID3D12PipelineState,
    alvos: ID3D12DescriptorHeap,
    pronto: ID3D12Fence,
    evento: HANDLE,
    vez: u64,
}

fn sombreador(b: &[u8]) -> D3D12_SHADER_BYTECODE {
    D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() }
}
/// Empresta um objeto a uma estrutura, sem contar mais uma referência.
fn emprestar<T: Interface>(o: &T) -> ManuallyDrop<Option<T>> {
    // SAFETY: a cópia nunca é destruída, e o dono dura mais do que a chamada que a usa.
    unsafe { core::mem::transmute_copy(o) }
}
fn estado(r: &ID3D12Resource, antes: D3D12_RESOURCE_STATES, depois: D3D12_RESOURCE_STATES) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: emprestar(r),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: antes,
                StateAfter: depois,
            }),
        },
    }
}

impl Placa {
    fn nova((vertices, cores): Sombreadores) -> Result<Self> {
        // SAFETY: estruturas locais, válidas durante cada chamada.
        unsafe {
            let mut d: Option<ID3D12Device> = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut d)?;
            let d = d.unwrap();
            let fila = d.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())?;
            let memoria: ID3D12CommandAllocator = d.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;

            let mut texto = None;
            let vazia = D3D12_ROOT_SIGNATURE_DESC::default();
            D3D12SerializeRootSignature(&vazia, D3D_ROOT_SIGNATURE_VERSION_1, &mut texto, None)?;
            let texto = texto.unwrap();
            let bytes = core::slice::from_raw_parts(texto.GetBufferPointer().cast::<u8>(), texto.GetBufferSize());
            let raiz: ID3D12RootSignature = d.CreateRootSignature(0, bytes)?;

            let mut p = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: emprestar(&raiz),
                VS: sombreador(vertices),
                PS: sombreador(cores),
                SampleMask: u32::MAX,
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            p.BlendState.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            p.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
            p.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
            p.RTVFormats[0] = FORMATO;
            let desenho: ID3D12PipelineState = d.CreateGraphicsPipelineState(&p)?;
            let lista: ID3D12GraphicsCommandList =
                d.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &memoria, &desenho)?;
            lista.Close()?;
            let alvos = d.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 2,
                ..Default::default()
            })?;
            let pronto = d.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let evento = CreateEventA(None, false, false, None)?;
            Ok(Self { d, fila, memoria, lista, raiz, desenho, alvos, pronto, evento, vez: 0 })
        }
    }
    fn alvo(&self, i: usize) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: chamadas simples.
        unsafe {
            let passo = self.d.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
            let inicio = self.alvos.GetCPUDescriptorHandleForHeapStart();
            D3D12_CPU_DESCRIPTOR_HANDLE { ptr: inicio.ptr + i * passo }
        }
    }
    /// Grava o desenho em `r`, que está em `repouso` antes e depois, e o que `mais` pedir.
    fn desenhar(
        &self,
        r: &ID3D12Resource,
        i: usize,
        (w, h): (u32, u32),
        repouso: D3D12_RESOURCE_STATES,
        mais: impl FnOnce(&ID3D12GraphicsCommandList),
    ) -> Result<()> {
        let l = &self.lista;
        // SAFETY: o uso anterior da lista já terminou; estruturas locais.
        unsafe {
            self.memoria.Reset()?;
            l.Reset(&self.memoria, &self.desenho)?;
            l.ResourceBarrier(&[estado(r, repouso, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            let alvo = self.alvo(i);
            l.ClearRenderTargetView(alvo, &FUNDO, None);
            l.OMSetRenderTargets(1, Some(&alvo), false, None);
            l.SetGraphicsRootSignature(&self.raiz);
            l.RSSetViewports(&[D3D12_VIEWPORT {
                Width: w as f32,
                Height: h as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            l.RSSetScissorRects(&[RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }]);
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            l.DrawInstanced(3, 1, 0, 0);
            l.ResourceBarrier(&[estado(r, D3D12_RESOURCE_STATE_RENDER_TARGET, repouso)]);
            mais(l);
            l.Close()?;
            self.fila.ExecuteCommandLists(&[Some(l.cast()?)]);
        }
        Ok(())
    }
    /// Espera a placa terminar tudo o que recebeu.
    fn esperar(&mut self) -> Result<()> {
        self.vez += 1;
        // SAFETY: chamadas simples.
        unsafe {
            self.fila.Signal(&self.pronto, self.vez)?;
            if self.pronto.GetCompletedValue() < self.vez {
                self.pronto.SetEventOnCompletion(self.vez, self.evento)?;
                if WaitForSingleObject(self.evento, 20_000) != WAIT_OBJECT_0 {
                    return Err(E_FAIL.into());
                }
            }
        }
        Ok(())
    }
}

fn exigir(ok: bool, nome: &str) -> Result<()> {
    if ok {
        return Ok(());
    }
    println!("         falhou: {nome}");
    Err(E_FAIL.into())
}

fn recurso(
    d: &ID3D12Device,
    onde: D3D12_HEAP_TYPE,
    r: D3D12_RESOURCE_DESC,
    e: D3D12_RESOURCE_STATES,
) -> Result<ID3D12Resource> {
    let mut out = None;
    let onde = D3D12_HEAP_PROPERTIES { Type: onde, ..Default::default() };
    // SAFETY: estruturas locais.
    unsafe { d.CreateCommittedResource(&onde, D3D12_HEAP_FLAG_NONE, &r, e, None, &mut out)? };
    out.ok_or(E_FAIL.into())
}

/// Desenha em uma imagem, copia para a memória e confere as cores.
fn fora_da_tela(sombreadores: Sombreadores) -> Result<()> {
    const LADO: u32 = 64;
    /// Cada linha copiada começa em um múltiplo de 256 bytes.
    const LINHA: u32 = 256;
    let mut p = Placa::nova(sombreadores)?;
    let uma = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
    let imagem = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: LADO.into(),
        Height: LADO,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: FORMATO,
        SampleDesc: uma,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
        ..Default::default()
    };
    let imagem = recurso(&p.d, D3D12_HEAP_TYPE_DEFAULT, imagem, D3D12_RESOURCE_STATE_COPY_SOURCE)?;
    let copia = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: (LINHA * LADO).into(),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: uma,
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let copia = recurso(&p.d, D3D12_HEAP_TYPE_READBACK, copia, D3D12_RESOURCE_STATE_COPY_DEST)?;
    // SAFETY: imagem deste dispositivo.
    unsafe { p.d.CreateRenderTargetView(&imagem, None, p.alvo(0)) };
    p.desenhar(&imagem, 0, (LADO, LADO), D3D12_RESOURCE_STATE_COPY_SOURCE, |l| {
        let de = D3D12_TEXTURE_COPY_LOCATION {
            pResource: emprestar(&imagem),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            ..Default::default()
        };
        let para = D3D12_TEXTURE_COPY_LOCATION {
            pResource: emprestar(&copia),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: FORMATO,
                        Width: LADO,
                        Height: LADO,
                        Depth: 1,
                        RowPitch: LINHA,
                    },
                },
            },
        };
        // SAFETY: a cópia cabe no destino.
        unsafe { l.CopyTextureRegion(&para, 0, 0, 0, &de, None) };
    })?;
    p.esperar()?;
    let mut dados: *mut c_void = core::ptr::null_mut();
    // SAFETY: recurso que o processador pode ler.
    unsafe { copia.Map(0, None, Some(&mut dados))? };
    // SAFETY: o recurso tem `LINHA * LADO` bytes, e a placa já terminou.
    let ponto =
        |x: u32, y: u32| unsafe { dados.cast::<u8>().add((y * LINHA + x * 4) as usize).cast::<[u8; 4]>().read() };
    let perto = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(&a, b)| a.abs_diff(b) <= 12);
    exigir(perto(ponto(1, 1), [26, 26, 51, 255]), "fundo")?;
    // O meio do triângulo mistura as três cores; perto de cada ponta, uma domina.
    exigir(perto(ponto(32, 40), [85, 85, 85, 255]), "mistura no meio")?;
    let maior = |x, y| {
        let c = ponto(x, y);
        (0..3).max_by_key(|&i| c[i]).unwrap()
    };
    exigir([maior(32, 10), maior(54, 56), maior(10, 56)] == [0, 1, 2], "uma cor em cada ponta")?;
    // SAFETY: mapeado acima.
    unsafe { copia.Unmap(0, None) };
    Ok(())
}

extern "system" fn responder(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: chamadas comuns da API.
    unsafe {
        if m == WM_DESTROY {
            PostQuitMessage(0);
        }
        DefWindowProcA(h, m, w, l)
    }
}

fn janela(quadros: u32) -> Result<()> {
    let (w, h) = (400, 300);
    let mut p = Placa::nova(DXBC)?;
    // SAFETY: estruturas locais e textos terminados em zero.
    unsafe {
        let programa = GetModuleHandleA(None)?;
        let classe = WNDCLASSA {
            lpfnWndProc: Some(responder),
            hInstance: programa.into(),
            lpszClassName: s!("directx"),
            ..Default::default()
        };
        RegisterClassA(&classe);
        let mut r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, false)?;
        let janela = CreateWindowExA(
            WINDOW_EX_STYLE(0),
            s!("directx"),
            s!("DirectX 12"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            100,
            100,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(programa.into()),
            None,
        )?;
        let fabrica: IDXGIFactory4 = CreateDXGIFactory1()?;
        let formato = DXGI_SWAP_CHAIN_DESC1 {
            Width: w,
            Height: h,
            Format: FORMATO,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let cadeia: IDXGISwapChain3 = fabrica.CreateSwapChainForHwnd(&p.fila, janela, &formato, None, None)?.cast()?;
        let imagens = [cadeia.GetBuffer::<ID3D12Resource>(0)?, cadeia.GetBuffer(1)?];
        for (i, imagem) in imagens.iter().enumerate() {
            p.d.CreateRenderTargetView(imagem, None, p.alvo(i));
        }
        for _ in 0..quadros {
            let mut m = MSG::default();
            while PeekMessageA(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    return Ok(());
                }
                DispatchMessageA(&m);
            }
            let i = cadeia.GetCurrentBackBufferIndex() as usize;
            p.desenhar(&imagens[i], i, (w, h), D3D12_RESOURCE_STATE_PRESENT, |_| {})?;
            cadeia.Present(1, DXGI_PRESENT(0)).ok()?;
            p.esperar()?;
        }
    }
    Ok(())
}

#[unsafe(no_mangle)]
extern "system" fn mainCRTStartup() -> u32 {
    let a = String::from_utf16_lossy(programas_windows::arguments());
    let r = match a.split_whitespace().collect::<Vec<_>>()[..] {
        ["janela"] => janela(u32::MAX),
        ["janela", n] => janela(n.parse().unwrap_or(1)),
        ["dxil"] => fora_da_tela(DXIL),
        _ => fora_da_tela(DXBC),
    };
    match r {
        Ok(()) => 0,
        Err(e) => {
            println!("         DirectX 12: erro {:#010x}", e.code().0);
            1
        }
    }
}
