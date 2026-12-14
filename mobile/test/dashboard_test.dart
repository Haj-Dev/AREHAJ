import 'package:app/api_client.dart';
import 'package:app/dashboard/dashboard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shows workflows with an enabled-state switch', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('Inbox triage'), findsOneWidget);
    expect(find.text('vdev'), findsOneWidget);
    expect(find.text('Version 2 · Active'), findsOneWidget);
    expect(find.byType(FloatingActionButton), findsNothing);
    expect(find.byType(Switch), findsOneWidget);
  });

  testWidgets('updates the workflow enabled state after the API succeeds', (
    tester,
  ) async {
    var updatedId = '';
    var updatedEnabled = true;
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
          setWorkflowEnabled: (id, enabled) async {
            updatedId = id;
            updatedEnabled = enabled;
          },
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(updatedId, 'workflow-1');
    expect(updatedEnabled, isFalse);
    expect(find.text('Version 2 · Disabled'), findsOneWidget);
  });

  testWidgets('keeps the workflow state and reports an update failure', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: DashboardPage(
          loadWorkflows: () async => const [
            WorkflowSummary(
              id: 'workflow-1',
              name: 'Inbox triage',
              enabled: true,
              version: 2,
            ),
          ],
          setWorkflowEnabled: (id, enabled) async {
            throw Exception('Request failed');
          },
        ),
      ),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.byType(Switch));
    await tester.pumpAndSettle();

    expect(find.text('Version 2 · Active'), findsOneWidget);
    expect(find.textContaining('Request failed'), findsOneWidget);
  });

  testWidgets('shows an empty state when no workflows exist', (tester) async {
    await tester.pumpWidget(
      MaterialApp(home: DashboardPage(loadWorkflows: () async => [])),
    );
    await tester.pumpAndSettle();

    expect(find.text('No workflows yet.'), findsOneWidget);
  });
}
