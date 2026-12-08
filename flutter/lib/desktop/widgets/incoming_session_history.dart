import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/widgets/dialog.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:get/get.dart';

void showIncomingSessionHistory() async {
  final RxList<Map<String, dynamic>> rows = RxList.empty(growable: true);
  try {
    final history = jsonDecode(await bind.mainGetIncomingSessionHistory());
    rows.addAll((history as List).cast<Map<String, dynamic>>());
  } catch (error) {
    showToast(error.toString());
    return;
  }
  gFFI.dialogManager.show((setState, close, context) {
    return CustomAlertDialog(
      title: Text(translate('Incoming session history')),
      contentBoxConstraints: const BoxConstraints(maxWidth: 800),
      content: Obx(() => rows.isEmpty
          ? Text(translate('Empty'))
          : ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 400),
              child: SingleChildScrollView(
                child: SingleChildScrollView(
                  scrollDirection: Axis.horizontal,
                  child: DataTable(
                    columnSpacing: 24,
                    columns: [
                      DataColumn(label: Text(translate('Start'))),
                      DataColumn(label: Text(translate('End'))),
                      DataColumn(label: Text(translate('ID'))),
                      DataColumn(label: Text(translate('Name'))),
                      DataColumn(label: Text(translate('Type'))),
                    ],
                    rows: rows
                        .map((row) => DataRow(cells: [
                              DataCell(Text(_time(row['start']))),
                              DataCell(Text(_time(row['end']))),
                              DataCell(Text(row['id']?.toString() ?? '')),
                              DataCell(Text(row['name']?.toString() ?? '')),
                              DataCell(Text(_type(row['kind']))),
                            ]))
                        .toList(),
                  ),
                ),
              ),
            )),
      actions: [
        Obx(() => dialogButton('Clear',
            onPressed: rows.isEmpty
                ? null
                : () => CommonConfirmDialog(
                        gFFI.dialogManager, '${translate('Confirm Delete')}?',
                        () async {
                      await bind.mainClearIncomingSessionHistory();
                      rows.clear();
                    }),
            isOutline: true)),
        dialogButton('Close', onPressed: close),
      ],
      onCancel: close,
    );
  });
}

String _time(dynamic ms) {
  if (ms is! int || ms <= 0) return '-';
  final t = DateTime.fromMillisecondsSinceEpoch(ms);
  String two(int n) => n.toString().padLeft(2, '0');
  return '${t.year}-${two(t.month)}-${two(t.day)} '
      '${two(t.hour)}:${two(t.minute)}:${two(t.second)}';
}

String _type(dynamic kind) {
  switch (kind) {
    case 'file':
      return translate('Transfer file');
    case 'camera':
      return translate('View camera');
    case 'terminal':
      return translate('Terminal');
    case 'port-forward':
      return translate('TCP tunneling');
    default:
      return translate('Control Remote Desktop');
  }
}
