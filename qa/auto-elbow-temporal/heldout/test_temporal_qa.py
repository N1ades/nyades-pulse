from __future__ import annotations

import hashlib
from pathlib import Path
import sys
import unittest

import numpy as np


class AdapterContract(unittest.TestCase):
    def setUp(self):
        try:
            import temporal_qa as qa
        except ModuleNotFoundError as e:
            if e.name == 'temporal_qa':
                self.fail('temporal_qa entry point does not exist')
            raise
        self.qa = qa

    def test_selects_first_two_complete_subjects_excluding_01(self):
        trials = ('Weight_Shift_1', 'Squat_Jump_1')
        table = {(s, t): (0, 0) for t in trials for s in (5, 3, 1, 2, 4)}
        table[2, trials[0]] = (0, 1)
        self.assertEqual(self.qa.select_subjects(table, (5, 3, 1, 2, 4)), (3, 4))
        del table[4, trials[1]]
        with self.assertRaises(ValueError):
            self.qa.select_subjects(table, (5, 3, 1, 2, 4))

    def test_28_columns_and_flags_seal_invalid_values(self):
        q = self.qa
        n = 2
        pose = np.arange(30, dtype=float).reshape((n, 15))
        waist = np.array([[.25, 1., -.2], [np.nan, 2., 3.]])
        acc = np.array([[9.80665, -4.903325, 0.], [1e9, 0., 0.]])
        gyr = np.array([[1., -.5, .25], [0., 0., 0.]])
        counts, imu = q.encode_imu(acc, gyr)
        inputs = q.Inputs(pose, np.array([True, False]), waist,
                          np.array([True, False]), counts, imu)
        rows = [s.split() for s in q.serialize(inputs).splitlines()]
        self.assertEqual([len(s) for s in rows], [28, 28])
        self.assertEqual(rows[0][:4], ['0', '1', '1', '1'])
        self.assertEqual(rows[0][-6:], ['1024', '-512', '0', '256', '-128', '64'])
        self.assertEqual(rows[1], ['10'] + ['0'] * 27)

    def test_parser_refuses_shift_flags_partial_nan_inf_and_negative_age(self):
        q = self.qa
        row = ['0', '1', '2', '3', '4', '5', '6', '.5', '.5', '.5', '1', '.01', '10']
        out = q.parse_output(' '.join(row), 1, {0: 'unavailable', 1: 'identified'})
        np.testing.assert_array_equal(out.points[0, 2], [.5, .5, .5])
        self.assertEqual(out.status[0], 'identified')
        for field, corrupt in ((0, '10'), (1, 'nan'), (2, 'inf'), (10, '8'), (11, '-1'),
                               (12, '-100'), (12, 'inf')):
            broken = row.copy()
            broken[field] = corrupt
            with self.subTest(field=field, corrupt=corrupt), self.assertRaises(ValueError):
                q.parse_output(' '.join(broken), 1, {0: 'unavailable', 1: 'identified'})
        with self.assertRaises(ValueError):
            q.parse_output(' '.join(row), 2, {0: 'unavailable', 1: 'identified'})

    def test_prepared_input_is_unchanged_by_truth_fields(self):
        q = self.qa
        paths = q.predictor_paths('R')
        self.assertTrue(paths.isdisjoint(q.truth_paths('R')))
        values = {
            'Marker.RFHD': [[1.1, 1.0, 1.7]],
            'Marker.LFHD': [[.9, 1.0, 1.7]],
            'Marker.RBHD': [[1.1, .9, 1.7]],
            'Marker.LBHD': [[.9, .9, 1.7]],
            'IMU.RHA.IMUPos': [[1.2, 1.1, 1.2]],
            'IMU.RHA.Marker1': [[1.2, 1.1, 1.2]],
            'IMU.RHA.Marker2': [[1.22, 1.1, 1.2]],
            'IMU.RHA.Marker3': [[1.2, 1.12, 1.2]],
            'IMU.PV.IMUPos': [[1., .9, 1.0]],
            'IMU.RFA.Acc': [[0., 0., 9.80665]],
            'IMU.RFA.Gyro': [[1., 0., 0.]],
        }
        m = {tuple(k.split('.')): np.array(v).T for k, v in values.items()}
        m[('IMU', 'RHA', 'IMURot')] = np.eye(3)[:, :, None]
        before = q.serialize(q.prepare(m, 'R'))
        extra = {k: np.full((3, 1), 123456.) for k in q.truth_paths('R')}
        after = q.serialize(q.prepare(m | extra, 'R'))
        self.assertEqual(before, after)
        fields = before.split()
        self.assertEqual(fields[:4], ['0', '1', '1', '1'])
        self.assertEqual(tuple(float(x) for x in fields[19:22]), (1., 1., -.9))

    def test_match_denominators_and_unsafe_over_5cm_not_equal_5cm(self):
        q = self.qa
        nan = float('nan')
        points = np.array([
            [[.1, 0., 0.], [.08, 0., 0.], [.05, 0., 0.]],
            [[.1, 0., 0.], [nan, nan, nan], [.051, 0., 0.]],
            [[.1, 0., 0.], [.08, 0., 0.], [nan, nan, nan]],
            [[nan, nan, nan], [nan, nan, nan], [nan, nan, nan]],
        ])
        out = q.Output(points, np.array(['identified', 'identified', 'stale', 'ambiguous']),
                       np.array([.01, .01, nan, .42]), np.array([10., 90., nan, 20.]))
        n = 4
        inputs = q.Inputs(np.zeros((n, 15)), np.array([True, True, True, False]),
                          np.zeros((n, 3)), np.array([True, False, True, False]),
                          np.zeros((n, 6), int), np.array([True, True, False, False]))
        ref = q.Truth(np.zeros((n, 3)), np.tile([0., .3, 0.], (n, 1)), np.ones(n, bool))
        report = q.summarize(q.evaluate(inputs, out, ref))
        self.assertEqual(report['eligible_frames'], 3)
        self.assertEqual(report['matched']['all_three']['frames'], 1)
        self.assertEqual(report['matched']['rc27_vs_hybrid']['frames'], 2)
        self.assertEqual(report['status_all']['stale'], 1)
        self.assertEqual(report['status_all']['ambiguous'], 1)
        self.assertEqual(report['identified']['frames'], 2)
        self.assertEqual(report['identified']['unsafe_gt_5_cm_frames'], 1)
        self.assertEqual(report['identified']['unsafe_gt_5_cm_pct_of_identified'], 50.)

    def test_freeze_enforces_hash_before_replay(self):
        q = self.qa
        with self.assertRaises(ValueError):
            q.checked_sha(Path(__file__), '0' * 64)
        expected = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
        self.assertEqual(q.checked_sha(Path(__file__), expected), expected)

    def test_subprocess_replay_uses_28_fields_and_keeps_all_rows(self):
        q = self.qa
        py = "import sys; s=sys.argv[1]; assert s=='L'; " \
             "lines=[r.split() for r in sys.stdin]; " \
             "assert all(len(r)==28 for r in lines); " \
             "print(*[r[0]+' '+('nan '*9)+'0 nan nan' for r in lines], sep='\\n')"
        n = 2
        inputs = q.Inputs(np.zeros((n, 15)), np.zeros(n, bool),
                          np.zeros((n, 3)), np.zeros(n, bool),
                          np.zeros((n, 6), int), np.zeros(n, bool))
        out = q.call([sys.executable, '-B', '-c', py, 'L'], inputs, {0: 'unavailable'})
        self.assertEqual(out.points.shape, (n, 3, 3))
        self.assertEqual(out.status.tolist(), ['unavailable', 'unavailable'])


    def test_mat_parser_materializes_predictors_and_truth_in_separate_passes(self):
        import struct
        import zlib

        def element(kind, data, padded=True):
            pad = b'\0' * (-len(data) % 8) if padded else b''
            return struct.pack('<II', kind, len(data)) + data + pad

        def base(name, dims, cls):
            return (element(6, struct.pack('<II', cls, 0))
                    + element(5, struct.pack('<' + 'i' * len(dims), *dims))
                    + element(1, name.encode('ascii')))

        def numeric(name, values):
            arr = np.asarray(values, dtype='<f8')
            return element(14, base(name, arr.shape, 6) + element(9, arr.tobytes(order='F')))

        def structure(name, values):
            fields = b''.join(k.encode('ascii').ljust(24, b'\0') for k in values)
            return element(14, base(name, (1, 1), 2) + element(5, struct.pack('<i', 24))
                           + element(1, fields) + b''.join(values.values()))

        xyz = [[1., 2.], [3., 4.], [5., 6.]]
        mats = [
            structure('Marker', {'RFHD': numeric('', xyz), 'RELBL': numeric('', xyz)}),
            structure('IMU', {'RFA': structure('', {'Gyr': numeric('', xyz)})}),
            numeric('Time', [[20., 20.01]]),
        ]
        data = (b'MATLAB 5.0 MAT-file'.ljust(116, b' ') + b'\0' * 8 + b'\0\1IM'
                + b''.join(element(15, zlib.compress(mat), padded=False) for mat in mats))
        predictors, clocks = self.qa.read_fields(data, {('Marker', 'RFHD'), ('IMU', 'RFA', 'Gyro')})
        labels, _ = self.qa.read_fields(data, {('Marker', 'RELBL')})
        self.assertEqual(set(predictors), {('Marker', 'RFHD'), ('IMU', 'RFA', 'Gyro'), ('Time',)})
        self.assertEqual(set(labels), {('Marker', 'RELBL'), ('Time',)})
        self.assertEqual(clocks, ['Time'])
        np.testing.assert_array_equal(predictors[('IMU', 'RFA', 'Gyro')], xyz)

    def test_strict_frozen_status_contract_refuses_wrong_fallback(self):
        good = '0 1 1 1 2 2 2 2 2 2 4 nan 140'
        result = self.qa.parse_output(good, 1)
        self.assertEqual(result.status.tolist(), ['stale'])
        for bad in ('0 1 1 1 2 2 2 3 2 2 4 nan 140',
                    '0 1 1 1 2 2 2 2 3 2 1 nan 140',
                    '0 1 1 1 2 2 2 2 2 2 3 .01 nan',
                    '0 1 1 1 2 2 2 2 2 2 0 nan nan'):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                self.qa.parse_output(bad, 1)

    def test_status_counts_make_zero_coverage_explicit(self):
        q = self.qa
        n = 2
        ev = q.Evaluation(np.ones(n, bool), np.ones(n, bool), np.zeros(n, bool), np.zeros(n, bool),
                          np.zeros((n, 3), bool), np.full((n, 3), np.nan), np.full((n, 3), np.nan),
                          np.array(['stale', 'stale']), np.full(n, np.nan), np.full(n, np.nan))
        report = q.summarize(ev)
        expected = {key: int(key == 'stale') * 2 for key in q.STATUS.values()}
        self.assertEqual(report['status_all'], expected)
        self.assertEqual(report['status_eligible'], expected)


if __name__ == '__main__':
    unittest.main()
