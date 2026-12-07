#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Pruebas deterministas (sin red) del bootstrap del canal.

El banco ya no prueba un modulo de Python: el script `tools/bootstrap_canal.py`
es ahora el binario `md-bootstrap-canal` (crates/herramientas) y este banco
comprueba que el BINARIO se comporta como el script que sustituye: los
mismos codigos de salida, el mismo self-test (26 pruebas) y el mismo texto
de ayuda.

Se ejecutan:
    python3 tests/test_bootstrap_canal.py
    crates/herramientas/target/release/md-bootstrap-canal --selftest
"""
import os
import shutil
import subprocess
import unittest

RAIZ = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def binario() -> str:
    """La ruta del binario nativo ("" si no esta compilado)."""
    cand = os.environ.get("MD_BOOTSTRAP_CANAL_BIN", "")
    if cand and os.path.isfile(cand):
        return cand
    for perfil in ('release', 'debug'):
        ruta = os.path.join(
            RAIZ, 'crates', 'herramientas', 'target', perfil, 'md-bootstrap-canal')
        if os.path.isfile(ruta):
            return ruta
    return shutil.which('md-bootstrap-canal') or ''


class TestBootstrapCanalNativo(unittest.TestCase):
    """El binario nativo se comporta como el script que sustituye."""

    @classmethod
    def setUpClass(cls):
        cls.bin = binario()
        if not cls.bin:
            raise AssertionError(
                'el binario md-bootstrap-canal no esta compilado: '
                'compila crates/herramientas antes de correr este banco')

    def correr(self, *args):
        p = subprocess.run([self.bin] + list(args), capture_output=True,
                           text=True, timeout=180)
        return p.returncode, p.stdout, p.stderr

    def test_el_selftest_pasa(self):
        rc, out, err = self.correr('--selftest')
        self.assertEqual(rc, 0, err)
        self.assertIn('Ran 26 tests', err)
        self.assertIn('OK', err)

    def test_la_ayuda_se_imprime(self):
        rc, out, _ = self.correr('--help')
        self.assertEqual(rc, 0)
        self.assertIn('--diagnostico', out)
        self.assertIn('--selftest', out)

    def test_la_version_se_imprime(self):
        rc, out, _ = self.correr('--version')
        self.assertEqual(rc, 0)
        self.assertIn('1.0.0', out)

    def test_una_opcion_desconocida_falla_con_2(self):
        rc, _, _ = self.correr('--no-existe-nunca-12345')
        self.assertEqual(rc, 2)


if __name__ == '__main__':
    unittest.main(verbosity=2)
